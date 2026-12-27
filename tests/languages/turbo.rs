use zeus::{Result, media::Movie, turbo};

async fn load() -> Result<()> {
    let mut clip = Movie::open("clip.webm").await?;
    assert!(clip.supported().await?);
    clip.seek(0).await?;
    let chunk = clip.read().await?.unwrap();
    assert!(chunk.key && !chunk.bytes.is_empty());
    let decoder = zeus::media::Decoder::new(&clip)?;
    let stale = decoder.next_frame_async();
    decoder.reset(&clip)?;
    assert!(matches!(stale.await, Err(zeus::Error(zeus::sys::WEB_ABORTED))));
    decoder.decode_ready().await?;
    drop(decoder.next_frame_async()); // Dropping a wait must leave the frame for the next reader.
    let waiting = decoder.next_frame_async();
    decoder.decode(&chunk)?;
    let flush = decoder.flush();
    let frame = waiting.await?.unwrap();
    flush.await?;
    assert!(decoder.next_frame_async().await?.is_none());
    assert!(decoder.next_frame().is_none());
    let pixels = frame.copy(zeus::sys::WC_RGBA);
    drop(frame);
    drop(decoder);
    assert_eq!(pixels.await?.len(), 256 * 144 * 4);
    zeus::log(&format!("Rust movie passed on rank {}", turbo::id()));
    Ok(())
}

fn play() {
    if turbo::count() > 1 {
        let peer = (turbo::id() + 1) % turbo::count();
        turbo::try_send(peer, 1, b"hello").unwrap();
        turbo::barrier().unwrap();
        let mut bytes = [0; 5];
        let from = (turbo::id() + turbo::count() - 1) % turbo::count();
        assert_eq!(turbo::try_recv(from, 1, &mut bytes), Ok(5));
        assert_eq!(bytes, *b"hello");
    }
}
zeus::game!(load, play);
