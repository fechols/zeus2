//! Replace src/lib.rs in a Rust starter. Run twice with the same save slot.
use std::cell::OnceCell;
use zeus::{Buffer, Error, Result, Subscription, sys};

thread_local! {
    static ON_EXIT: OnceCell<Subscription> = const { OnceCell::new() };
}

async fn load() -> Result<()> {
    let previous = match zeus::read_file("runs").await {
        Ok(bytes) => {
            let word = bytes
                .to_vec()
                .try_into()
                .map_err(|_| Error(sys::WEB_INVALID))?;
            u32::from_le_bytes(word)
        }
        Err(Error(sys::WEB_NOT_FOUND)) => 0,
        Err(error) => return Err(error),
    };
    let runs = previous.saturating_add(1);
    zeus::log(&format!("Run {runs}"));
    let checkpoint = Buffer::copy(&runs.to_le_bytes())?;
    let listener = zeus::listen(sys::EVENT_PAGEHIDE, move |_| {
        let snapshot = checkpoint.clone();
        zeus::spawn_local(async move {
            match zeus::save("runs", &snapshot).await {
                Ok(()) => zeus::log("Checkpoint committed"),
                Err(error) => zeus::log(&format!("Checkpoint failed {error:?}")),
            }
        });
    });
    ON_EXIT.with(|slot| assert!(slot.set(listener).is_ok()));
    Ok(())
}

fn play() {
    zeus::close_game();
}

zeus::game!(load, play);
