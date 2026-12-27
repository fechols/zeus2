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
    let src = zeus::Buffer::copy(&[0, 0, 0, 0, 4, 3, 2, 1])?;
    let write = queue.write_buffer_async(&staging, 0, &src, 4, 4);
    drop(src);
    write.await?;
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
    let screen = zeus::gpu::Screen::new().await?;
    let watched = adapter.device().await?;
    zeus::spawn_local(async move {
        let _ = watched.lost().await;
        drop(watched);
    });
    let original = zeus::fetch("tone.opus").await?;
    let input = original.clone();
    let audio = AudioContext::new_async().await?;
    let impulse = audio.create_buffer_async(1, 4096, 48000.).await?;
    let conv = audio.convolver()?;
    let set = conv.set_buffer_async(Some(&impulse));
    drop(impulse);
    set.await?;
    let wave = audio.create_periodic_wave_async(&[], &[0., 1.], false).await?;
    let node = audio.oscillator(440.)?;
    node.set_periodic_wave(&wave);
    let ended = node.ended();
    node.start(0.);
    node.stop(0.001);
    ended.await?;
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
    SCREEN.with(|s| assert!(s.set(screen).is_ok()));
    zeus::log("owned results passed");
    Ok(())
}
thread_local! { static SCREEN: OnceCell<zeus::gpu::Screen> = const { OnceCell::new() }; }

fn play() {
    zeus::spawn_local(async {
        assert!(zeus::next_animation_frame().await.unwrap() >= 0.);
        zeus::storage_estimate().await.unwrap();
        SCREEN.with(|cell| {
            let screen = cell.get().unwrap();
            let config = sys::WGPUSurfaceConfiguration {
                format: sys::WGPUTextureFormat_RGBA8Unorm,
                width: 640, height: 360,
                ..Default::default()
            };
            let resizing = screen.surface.configure_async(&screen.device, config, &[]);
            zeus::spawn_local(async move {
                assert!(matches!(resizing.await, Err(zeus::Error(sys::WEB_ABORTED))));
                zeus::log("resize cancelled on pagehide");
            });
        });
        zeus::close_game();
    });
}
zeus::game!(load, play);
