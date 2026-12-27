// Exercise shared ownership, detached operations and pagehide on the same pump.
use std::cell::OnceCell;
use zeus::{self, Result, media::AudioContext, sys};

thread_local! {static SAVE: OnceCell<zeus::Subscription> = const { OnceCell::new() };}

async fn load() -> Result<()> {
    // The language runtime can use WASI without acquiring a host directory.
    assert!(std::env::vars_os().next().is_none());
    assert!(std::fs::File::open("manifest.json").is_err());
    assert!(!zeus::fetch("manifest.json").await?.is_empty());
    let clock = std::time::Instant::now();
    std::thread::yield_now();
    println!("WASI clock and stdout passed at {:?}", clock.elapsed());
    let instance = zeus::gpu::Instance::new()?;
    let adapter = instance.adapter().await?;
    let device = adapter.device().await?;
    let bytes = zeus::fetch("answer.spv").await?.to_vec();
    let words: Vec<_> = bytes
        .chunks_exact(4)
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
        .collect();
    let module = device.shader(&words)?;
    assert_eq!(module.compilation_info().await?, 0);
    let compiling = device.compute_pipeline(&module);
    drop(module);
    let _pipeline = compiling.await?;
    let mut staging = device.buffer(4, sys::WGPUBufferUsage_MapRead | sys::WGPUBufferUsage_CopyDst)?;
    let queue = device.queue()?;
    queue.write(&staging, 0, &[4, 3, 2, 1]);
    queue.submitted().await?;
    let mapping = staging.mapped(sys::WGPUMapMode_Read, 0, 4).await?;
    let mut dst = [0; 4];
    mapping.read(0, &mut dst)?;
    assert_eq!(dst, [4, 3, 2, 1]);
    drop(mapping);
    let lost = device.lost();
    device.destroy();
    assert_eq!(lost.await?, sys::WGPUDeviceLostReason_Destroyed);
    // Keep a second loss listener parked while the pagehide task chains I/O.
    let watched = adapter.device().await?;
    zeus::spawn_local(async move {
        let _ = watched.lost().await;
        drop(watched);
    });
    let original = zeus::fetch("tone.opus").await?;
    let input = original.clone();
    let audio = AudioContext::new()?;
    let pending = audio.decode(&input);
    drop(input);
    let sound = pending.await?;
    assert!(sound.frames() > 0);
    drop(sound);
    audio.suspend().await?;
    audio.resume().await?;
    audio.close().await?;
    let packed = zeus::compress(sys::COMPRESSION_FORMAT_ZSTD, &original).await?;
    let unpacked = zeus::decompress(sys::COMPRESSION_FORMAT_ZSTD, &packed).await?;
    assert_eq!(unpacked.to_vec(), original.to_vec());
    let writing = zeus::save("test", &original);
    drop(original);
    writing.await?;
    assert_eq!(zeus::read_file("test").await?.to_vec(), unpacked.to_vec());
    assert!(matches!(
        zeus::read_file("missing").await,
        Err(zeus::Error(sys::WEB_NOT_FOUND))
    ));
    let on_close = zeus::listen(sys::EVENT_PAGEHIDE, move |_| {
        let bytes = unpacked.clone();
        zeus::spawn_local(async move {
            zeus::create_directory("slots").await.unwrap();
            zeus::save("slots/exit", &bytes).await.unwrap();
            zeus::log("shutdown chain passed");
        });
    });
    SAVE.with(|s| assert!(s.set(on_close).is_ok()));
    zeus::log("owned results passed");
    Ok(())
}
fn play() {
    zeus::spawn_local(async {
        zeus::storage_estimate().await.unwrap();
        zeus::close_game();
    });
}
zeus::game!(load, play);
