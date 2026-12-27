use std::cell::OnceCell;
use zeus::{Result, gpu::Screen, next_animation_frame};

thread_local! { static SCREEN: OnceCell<Screen> = const { OnceCell::new() }; }

async fn load() -> Result<()> {
    let display = Screen::new().await?;
    SCREEN.with(|cell| assert!(cell.set(display).is_ok()));
    Ok(())
}

fn play() {
    let mut next = next_animation_frame();
    zeus::spawn_local(async move {
        while let Ok(ms) = next.await {
            SCREEN.with(|cell| {
                let green = 0.5 + 0.3 * (ms * 0.002).cos();
                let _ = cell.get().unwrap().clear([0.04, green, 0.85, 1.0]);
            });
            next = next_animation_frame();
        }
    });
}
zeus::game!(load, play);
