use zeus::physics::*;

async fn sample<const D: u32>() {
    let w = World::<D>::new().unwrap();
    let mut edits = [Command::default(); 4];
    edits[0].op = op::GRAVITY;
    edits[0].p[1] = -10.;
    edits[1].op = op::BODY;
    edits[1].id = 1;
    edits[1].p[1] = 4.;
    edits[2].op = op::COLLIDER;
    edits[2].kind = kind::BALL;
    edits[2].a = 1;
    edits[2].params[0] = 0.5;
    edits[3].op = op::DEBUG;
    edits[3].a = 1;
    let pending = w.submit(&edits, &[], 60).unwrap();
    edits[1].p[1] = 100.;
    std::hint::black_box(&edits);
    let ticket = pending.await.unwrap();
    let mut results = [ResultRecord::default(); 4];
    assert_eq!(ticket.results(&mut results).unwrap(), 4);
    assert!(results.iter().all(|r| r.status == status::OK));
    let mut states = [BodyState::default()];
    let (frame, count) = w.read(&mut states).unwrap();
    assert_eq!((frame.tick, count), (60, 1));
    assert!(frame.lines > 0);
    zeus::log(&format!("Physics sample {D} {:.5}", states[0].p[1]));
    let copy = w.capture().unwrap().await.unwrap().restore().unwrap();
    copy.step().unwrap().await.unwrap();
    assert_eq!(copy.read(&mut states).unwrap().0.tick, 61);
}

async fn load() -> zeus::Result<()> {
    sample::<2>().await;
    sample::<3>().await;
    Ok(())
}
fn run() {
    zeus::log("Physics RUST OK");
    if zeus::turbo::count() == 1 {
        zeus::close_game();
    }
}
zeus::game!(load, run);
