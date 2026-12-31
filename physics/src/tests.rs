use super::*;
use Dimension::*;
use abi::call::*;
use std::sync::atomic::AtomicU64;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

#[derive(Default)]
struct Ram(Mutex<Vec<u8>>, usize);
impl Memory for Ram {
    fn owner(&self) -> usize {
        self.1
    }
    fn read(&self, addr: u64, n: usize) -> Option<Vec<u8>> {
        Some(lock(&self.0).get(addr as usize..)?.get(..n)?.to_vec())
    }
    fn write(&self, addr: u64, data: &[u8]) -> bool {
        let mut ram = lock(&self.0);
        if let Some(dst) = ram
            .get_mut(addr as usize..)
            .and_then(|b| b.get_mut(..data.len()))
        {
            dst.copy_from_slice(data);
            true
        } else {
            false
        }
    }
}
#[derive(Default)]
struct Clock(
    AtomicU64,
    AtomicBool,
    Mutex<Option<(Sender<()>, Receiver<()>)>>,
);
impl Host for Clock {
    fn clock(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
    fn process(&self, _: usize, _: u64, _: u64, _: u64, c: &mut Contact) -> bool {
        if let Some((entered, resume)) = lock(&self.2).take() {
            entered.send(()).unwrap();
            if resume.recv_timeout(Duration::from_secs(5)).is_err() {
                return false;
            }
        }
        self.1.store(true, Ordering::Relaxed);
        c.accept = 0;
        true
    }
}
struct Test {
    d: Dimension,
    engine: Engine,
    mem: Ram,
    clock: Arc<Clock>,
    world: u64,
}
impl Test {
    fn new(d: Dimension, det: bool) -> Self {
        let clock = Arc::new(Clock::default());
        let engine = Engine::new(clock.clone(), det);
        let mem = Ram(Mutex::new(vec![0; 65536]), 0);
        let world = engine.call(d, &mem, NEW, &[]).unwrap() as u64;
        Self {
            d,
            engine,
            clock,
            mem,
            world,
        }
    }
    fn raw(&self, f: u32, a: &[u64]) -> Result<u32, u32> {
        self.engine.call(self.d, &self.mem, f, a)
    }
    fn call(&self, f: u32, a: &[u64]) -> u64 {
        self.raw(f, a).unwrap() as u64
    }
    fn get<T: bytemuck::Pod>(&self, at: u64) -> T {
        bytemuck::pod_read_unaligned(&self.mem.read(at, size_of::<T>()).unwrap())
    }
    fn finish(&self, t: u64) {
        let start = std::time::Instant::now();
        while self.call(POLL, &[t]) == 1 {
            self.engine.advance();
            std::thread::yield_now();
            assert!(start.elapsed().as_secs() < 5);
        }
        assert_eq!(self.call(POLL, &[t]), 0);
    }
    fn enqueue(&self, commands: &[Command], steps: u64) -> u64 {
        assert!(self.mem.write(0, bytemuck::cast_slice(commands)));
        self.call(SUBMIT, &[self.world, 0, commands.len() as u64, 0, 0, steps])
    }
    fn batch(&self, c: &[Command], steps: u64) -> Vec<ResultRecord> {
        let t = self.enqueue(c, steps);
        self.finish(t);
        assert_eq!(self.call(RESULTS, &[t, 0, c.len() as u64]), c.len() as u64);
        self.call(RELEASE, &[t]);
        (0..c.len())
            .map(|i| self.get((i * size_of::<ResultRecord>()) as u64))
            .collect()
    }
    fn frame(&self) -> Frame {
        self.call(READ, &[self.world, 0, 256, 100]);
        self.get(0)
    }
    fn sample(&self) -> BodyState {
        assert!(self.frame().count > 0);
        self.get(256)
    }
}
fn cmd(op: u32) -> Command {
    Command {
        op,
        ..Default::default()
    }
}
fn setup() -> [Command; 3] {
    let mut floor = Command {
        id: 3,
        kind: kind::BOX,
        p: [0., -1., 0., 0.],
        flags: flag::EVENTS,
        ..cmd(op::COLLIDER)
    };
    floor.params[..3].copy_from_slice(&[10., 1., 10.]);
    [
        Command {
            id: 1,
            p: [0., 2., 0., 0.],
            ..cmd(op::BODY)
        },
        Command {
            id: 2,
            kind: kind::BALL,
            a: 1,
            params: [0.5; 8],
            ..cmd(op::COLLIDER)
        },
        floor,
    ]
}

#[test]
fn falling_balls_and_queries() {
    for d in [Two, Three] {
        let t = Test::new(d, true);
        let job = t.enqueue(&setup(), 100);
        lock(&t.mem.0).fill(0xff); // submitted buffers are never borrowed
        assert_eq!(t.frame().tick, 0);
        t.finish(job);
        let state = t.sample();
        assert!((state.p[1] - 0.5).abs() < 0.05, "{state:?}");
        assert!(t.call(EVENTS, &[t.world, 0, 64]) >= 1);
        assert_eq!(t.get::<Event>(0).kind, kind::START);
        let mut ray = Command {
            p: [0., 8., 0., 0.],
            v: [0., -1., 0., 0.],
            ..cmd(op::RAY)
        };
        ray.params[0] = 100.;
        let r = t.batch(
            &[
                ray,
                Command {
                    a: 1,
                    ..cmd(op::DEBUG)
                },
            ],
            0,
        );
        assert_eq!(r[0].id, 2);
        assert!(t.frame().lines > 0);
        let r = t.batch(
            &[
                Command {
                    id: 1,
                    ..cmd(op::REMOVE)
                },
                Command {
                    id: 2,
                    ..cmd(op::REMOVE)
                },
                Command {
                    id: 1,
                    ..cmd(op::BODY)
                },
            ],
            0,
        );
        assert_eq!(r[0].status, 0);
        assert_eq!(r[1].status, status::STALE);
        assert_eq!(r[2].status, status::STALE);
    }
}

#[test]
fn manual_and_automatic_are_independent() {
    let t = Test::new(Two, true);
    let other = t.call(NEW, &[]);
    t.batch(
        &[Command {
            a: 60,
            ..cmd(op::RUN)
        }],
        0,
    );
    for line in 1..=120 {
        t.clock.0.store(line * 1_000_000 / 120, Ordering::Relaxed);
        t.engine.advance();
    }
    assert_eq!(t.frame().tick, 60);
    t.call(READ, &[other, 0, 0, 0]);
    assert_eq!(t.get::<Frame>(0).tick, 0);
    t.clock.0.store(10_000_000, Ordering::Relaxed);
    for _ in 0..10 {
        t.engine.advance();
    }
    assert_eq!(t.frame().tick, 62);
    assert!(t.frame().dropped_us > 8_000_000);
    t.batch(&[cmd(op::PAUSE)], 0);
    t.batch(&[], 5);
    assert_eq!(t.frame().tick, 67);
}

#[test]
fn late_block_replays_to_the_same_frame() {
    for threaded in [false, true] {
        let mut t = Test::new(Two, !threaded);
        t.batch(&setup(), 12);
        let image = t.call(CAPTURE, &[t.world]);
        t.finish(image);
        let strike = Command {
            id: 1,
            v: [3., 0., 0., 0.],
            ..cmd(op::IMPULSE)
        };
        t.batch(&[strike], 3); // predicted no guard
        assert!(t.sample().p[0] > 0.);
        let fork = t.call(RESTORE, &[image]);
        t.call(FREE, &[t.world]);
        t.world = fork;
        t.batch(&[], 3); // correct prediction: blocked
        let recovered = t.sample();
        let baseline = Test::new(Two, true);
        baseline.batch(&setup(), 15);
        assert_eq!(recovered, baseline.sample());
        assert_eq!(t.frame().tick, 15);
        t.call(RELEASE, &[image]);
        assert_eq!(t.raw(RESTORE, &[image]), Err(status::STALE));
    }
}
#[test]
fn display_and_submission_stay_live_during_a_solver_callback() {
    let t = Test::new(Two, false);
    let mut scene = setup();
    scene[0].p[1] = 0.25;
    scene[1].flags = flag::HOOKS;
    t.batch(&scene, 0);
    t.finish(t.call(HOOK, &[t.world, 1, 0, 32]));
    let previous = t.sample();
    let (entered, waiting) = channel();
    let (resume, paused) = channel();
    *lock(&t.clock.2) = Some((entered, paused));
    let running = t.enqueue(&[], 1);
    waiting.recv_timeout(Duration::from_secs(5)).unwrap();
    // This worker cannot finish the tick until the cartridge has read and
    // queued another job. No timing assumption about thread scheduling.
    assert_eq!(t.sample(), previous);
    let next = t.enqueue(&[], 2);
    assert_eq!(t.frame().queue, 1);
    assert_eq!(t.call(POLL, &[running]), status::PENDING as u64);
    t.call(RELEASE, &[running]);
    resume.send(()).unwrap();
    t.finish(next);
    assert_eq!(t.frame().tick, 3);
    assert_eq!(t.raw(POLL, &[running]), Err(status::STALE));
}

#[test]
fn manual_batches_yield_to_other_worlds_and_cannot_advance_an_automatic_world() {
    let t = Test::new(Three, true);
    let other = t.call(NEW, &[]);
    let first = t.enqueue(&[], 4);
    let second = t.call(SUBMIT, &[other, 0, 0, 0, 0, 1]);
    t.engine.advance();
    t.engine.advance();
    assert_eq!(t.frame().tick, 1);
    assert_eq!(t.call(POLL, &[first]), status::PENDING as u64);
    assert_eq!(t.call(POLL, &[second]), status::OK as u64);
    t.finish(first);
    t.batch(
        &[Command {
            a: 120,
            ..cmd(op::RUN)
        }],
        0,
    );
    let rejected = t.enqueue(&[], 1);
    t.engine.advance();
    assert_eq!(t.call(POLL, &[rejected]), status::BUSY as u64);
    assert_eq!(t.frame().tick, 4);
}

#[test]
fn worklet_can_veto_contact() {
    let t = Test::new(Three, true);
    let mut c = setup();
    c[1].flags = flag::HOOKS;
    t.finish(t.call(HOOK, &[t.world, 1, 0, 32]));
    t.batch(&c, 60);
    assert!(t.clock.1.load(Ordering::Relaxed));
    assert!(t.sample().p[1] < 0.);
}
#[test]
fn bad_memory_dimensions_owners_and_bounded_submission() {
    let t = Test::new(Two, true);
    assert_eq!(
        t.raw(SUBMIT, &[t.world, u64::MAX, 1, 0, 0, 0]),
        Err(status::MEMORY)
    );
    assert_eq!(
        t.raw(SUBMIT, &[t.world, 0, u64::MAX, 0, 0, 0]),
        Err(status::FULL)
    );
    assert_eq!(t.raw(READ, &[t.world, 65535, 0, 0]), Err(status::MEMORY));
    assert_eq!(
        t.engine.call(Three, &t.mem, FREE, &[t.world]),
        Err(status::STALE)
    );
    assert_eq!(
        t.engine
            .call(Two, &Ram(Mutex::default(), 1), FREE, &[t.world]),
        Err(status::STALE)
    );
    let first = t.enqueue(&[], 1);
    for _ in 1..abi::MAX_TICKETS {
        t.enqueue(&[], 1);
    }
    assert_eq!(t.raw(SUBMIT, &[t.world, 0, 0, 0, 0, 0]), Err(status::FULL));
    t.call(FREE, &[t.world]);
    assert_eq!(t.call(POLL, &[first]), status::CLOSED as u64);
}
#[test]
fn soft_particles_and_joints() {
    for d in [Two, Three] {
        let t = Test::new(d, true);
        let c = [
            Command {
                id: 1,
                kind: kind::FIXED,
                ..cmd(op::BODY)
            },
            Command {
                id: 2,
                params: [1.; 8],
                ..cmd(op::BODY)
            },
            Command {
                id: 3,
                kind: kind::HINGE,
                a: 1,
                b: 2,
                ..cmd(op::JOINT)
            },
            Command {
                id: 3,
                params: [1.; 8],
                ..cmd(op::MOTOR)
            },
            Command {
                id: 4,
                kind: kind::SOFT_ROPE,
                a: 10,
                v: [2., 0., 0., 0.],
                flags: flag::STREAM,
                ..cmd(op::SOFT)
            },
            Command {
                id: 4,
                b: 1,
                ..cmd(op::PIN)
            },
        ];
        assert!(t.batch(&c, 3).iter().all(|r| r.status == 0));
        assert!(t.frame().particles >= 10);
        assert_eq!(t.get::<Frame>(0).tick, 3);
    }
}

#[test]
fn bodies_in_contact_keep_their_solver_state_after_restore() {
    for d in [Two, Three] {
        let mut t = Test::new(d, true);
        t.batch(&setup(), 60);
        let capture = t.call(CAPTURE, &[t.world]);
        t.finish(capture);
        t.batch(&[], 20);
        let expected = t.sample();
        let old = t.world;
        t.world = t.call(RESTORE, &[capture]);
        t.call(RELEASE, &[capture]);
        t.call(FREE, &[old]);
        t.batch(&[], 20);
        assert_eq!(t.sample(), expected);
    }
}

#[test]
fn multibody_ik_controllers_and_shape_sweeps() {
    for d in [Two, Three] {
        let t = Test::new(d, true);
        let mut cmds = vec![
            Command {
                id: 1,
                kind: kind::FIXED,
                ..cmd(op::BODY)
            },
            Command {
                id: 2,
                params: [1.; 8],
                ..cmd(op::BODY)
            },
            Command {
                id: 3,
                kind: kind::HINGE,
                a: 1,
                b: 2,
                flags: flag::MULTIBODY,
                ..cmd(op::JOINT)
            },
            Command {
                id: 3,
                p: [1., 1., 0., 0.],
                ..cmd(op::IK)
            },
            Command {
                id: 4,
                kind: kind::BALL,
                params: [0.1; 8],
                ..cmd(op::SHAPE)
            },
            Command {
                id: 5,
                kind: kind::BOX,
                p: [0., -1., 0., 0.],
                params: [1.; 8],
                ..cmd(op::COLLIDER)
            },
            Command {
                id: 5,
                a: u32::MAX,
                b: u32::MAX,
                ..cmd(op::GROUPS)
            },
            cmd(op::DETECT),
            Command {
                b: 4,
                p: [0., 1., 0., 0.],
                v: [0., -1., 0., 0.],
                params: [5.; 8],
                ..cmd(op::SHAPE_CAST)
            },
            Command {
                id: 6,
                ..cmd(op::CHARACTER)
            },
            Command {
                id: 6,
                b: 4,
                p: [0., 1., 0., 0.],
                v: [0., -2., 0., 0.],
                ..cmd(op::MOVE)
            },
            Command {
                id: 7,
                params: [0.5; 8],
                ..cmd(op::PID)
            },
            Command {
                id: 7,
                a: 2,
                p: [0., 1., 0., 0.],
                ..cmd(op::CORRECT)
            },
        ];
        if d == Three {
            cmds.extend([
                Command {
                    id: 8,
                    params: [1.; 8],
                    p: [0., 1., 0., 0.],
                    ..cmd(op::BODY)
                },
                Command {
                    id: 9,
                    a: 8,
                    ..cmd(op::VEHICLE)
                },
                Command {
                    id: 9,
                    v: [0., -1., 0., 0.],
                    w: [1., 0., 0., 0.],
                    params: [0.5; 8],
                    ..cmd(op::WHEEL)
                },
                Command {
                    id: 9,
                    params: [0.5; 8],
                    ..cmd(op::DRIVE)
                },
            ]);
        }
        let r = t.batch(&cmds, 1);
        for (cmd, result) in cmds.iter().zip(&r) {
            assert_eq!(result.status, 0, "{cmd:?}");
        }
        assert_eq!(r[8].id, 5);
        assert!(r[10].v[1] > -1.1);
        if d == Three {
            let a = t.batch(
                &[
                    Command {
                        id: 9,
                        ..cmd(op::WHEEL_STATE)
                    },
                    Command {
                        id: 8,
                        ..cmd(op::REMOVE)
                    },
                ],
                1,
            );
            assert!(a.iter().all(|r| r.status == 0));
        }
    }
}

#[test]
fn deformables_publish_and_restore_particles() {
    for (d, k) in [
        (Two, kind::GRID),
        (Three, kind::CLOTH),
        (Three, kind::VOLUME),
    ] {
        let mut t = Test::new(d, true);
        let r = t.batch(
            &[
                Command {
                    id: 1,
                    kind: k,
                    a: 3,
                    b: 3,
                    flags: flag::STREAM | flag::FEM,
                    v: if k == kind::CLOTH {
                        [1., 0., 0., 0.]
                    } else {
                        [1.; 4]
                    },
                    w: [0., 0., 1., 0.],
                    params: [0., 0., 3., 0., 0., 0., 0., 0.],
                    ..cmd(op::SOFT)
                },
                Command {
                    id: 1,
                    b: 1,
                    ..cmd(op::PIN)
                },
                Command {
                    id: 1,
                    a: 2,
                    v: [0., 1., 0., 0.],
                    ..cmd(op::SOFT_IMPULSE)
                },
            ],
            2,
        );
        assert!(r.iter().all(|r| r.status == 0), "{r:?}");
        assert!(t.frame().particles >= 9);
        let save = t.call(CAPTURE, &[t.world]);
        t.finish(save);
        let query = Command {
            id: 1,
            a: 2,
            ..cmd(op::PARTICLE)
        };
        t.batch(&[], 2);
        let result = t.batch(&[query], 0);
        t.world = t.call(RESTORE, &[save]);
        t.batch(&[], 2);
        assert_eq!(t.batch(&[query], 0), result);
        let huge = Command {
            kind: k,
            a: 16384,
            b: 16384,
            params: [3.; 8],
            ..cmd(op::SOFT)
        };
        assert_eq!(t.batch(&[huge], 0)[0].status, status::FULL);
    }
}

#[test]
fn geometry_offsets_are_checked_and_copied() {
    for d in [Two, Three] {
        let t = Test::new(d, true);
        let mut c = Command {
            kind: kind::HEIGHTFIELD,
            offset: 1,
            len: 4,
            b: 2,
            params: [1.; 8],
            ..cmd(op::SHAPE)
        };
        assert!(t.mem.write(0, bytemuck::bytes_of(&c)));
        assert_eq!(
            t.raw(SUBMIT, &[t.world, 0, 1, 1024, 4, 0]),
            Err(status::INVALID)
        );
        let ticket = t.call(SUBMIT, &[t.world, 0, 1, 1024, 5, 0]);
        t.finish(ticket);
        assert_eq!(t.call(RESULTS, &[ticket, 0, 1]), 1);
        assert_eq!(t.get::<ResultRecord>(0).status, 0);
        c.offset = 0;
        c.len = 0;
        c.v[0] = f32::NAN;
        assert!(t.mem.write(0, bytemuck::bytes_of(&c)));
        assert_eq!(
            t.raw(SUBMIT, &[t.world, 0, 1, 0, 0, 0]),
            Err(status::INVALID)
        );
    }
}

#[test]
fn reservations_follow_pending_jobs_and_reclaim_terminated_owners() {
    #[derive(Default)]
    struct Budget(AtomicU64);
    impl Host for Budget {
        fn clock(&self) -> u64 {
            0
        }
        fn reserve(&self, n: u64) -> bool {
            self.0
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |p| {
                    (p + n <= 10).then_some(p + n)
                })
                .is_ok()
        }
        fn release(&self, n: u64) {
            assert!(self.0.fetch_sub(n, Ordering::Relaxed) >= n);
        }
        fn process(&self, _: usize, _: u64, _: u64, _: u64, _: &mut Contact) -> bool {
            false
        }
    }
    let budget = Arc::new(Budget::default());
    let engine = Engine::new(budget.clone(), true);
    let mem = Ram(Mutex::new(vec![0; 131072]), 7);
    let call = |f, args: &[u64]| engine.call(Dimension::Two, &mem, f, args);
    let id = call(NEW, &[]).unwrap() as u64;
    assert_eq!(call(NEW, &[]), Err(status::MEMORY));
    assert_eq!(call(SUBMIT, &[id, 0, 1, 0, 40000, 0]), Err(status::MEMORY));
    assert_eq!(
        call(SUBMIT, &[id, u64::MAX, 1, 0, 0, 0]),
        Err(status::MEMORY)
    );
    assert_eq!(budget.0.load(Ordering::Relaxed), 8);
    let t = call(SUBMIT, &[id, 0, 1, 0, 20000, 0]).unwrap() as u64;
    assert_eq!(budget.0.load(Ordering::Relaxed), 10);
    engine.advance();
    assert_eq!(budget.0.load(Ordering::Relaxed), 9);
    call(RELEASE, &[t]).unwrap();
    let ticket = call(SUBMIT, &[id, 0, 1, 0, 20000, 0]).unwrap();
    call(RELEASE, &[ticket as u64]).unwrap();
    assert_eq!(budget.0.load(Ordering::Relaxed), 10);
    engine.close_owner(7);
    assert_eq!(budget.0.load(Ordering::Relaxed), 0);
    assert_eq!(call(FREE, &[id]), Err(status::STALE));
}
