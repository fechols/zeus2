use std::cell::OnceCell;
use zeus::{Result, gpu::Screen, request_frame};

thread_local! { static SCREEN: OnceCell<Screen> = const { OnceCell::new() }; }

async fn load() -> Result<()> {
    let display = Screen::new().await?;
    SCREEN.with(|cell| assert!(cell.set(display).is_ok()));
    Ok(())
}

extern "C" fn frame(ms: f64) {
    SCREEN.with(|cell| {
        let green = 0.5 + 0.3 * (ms * 0.002).cos();
        let _ = cell.get().unwrap().clear([0.04, green, 0.85, 1.0]);
    });
    request_frame(frame);
}

fn play() {
    request_frame(frame);
}
zeus::game!(load, play);
