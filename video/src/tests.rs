use super::*;
use std::cell::RefCell;
use std::time::{Duration, Instant};

#[test]
fn only_checked_eight_bit_decoder_is_linked() {
    assert_eq!(
        rav1d_safe::enabled_features(),
        "bitdepth_8, safety:forbid-unsafe"
    );
}

macro_rules! sample {
    ($name:literal) => {
        include_bytes!(concat!("../testdata/", $name, ".obu")).as_slice()
    };
}

#[test]
fn configuration_and_bitstream_are_checked_separately() {
    let config = av1::Config::parse("av01.0.04M.08", 0, 0, 0, 4 << 2 | 2, 0).unwrap();
    assert_eq!(config.max_threads, 4);
    assert!(config.low_latency && !config.flip);
    assert!(av1::Config::parse("av01.0.04M.08", 0, 0, 0, 5 << 2, 0).is_err());
    let supported = |codec, w, h| av1::Config::parse(codec, w, h, 0, 0, 0).is_ok();
    for s in [
        "av01.0.08M.08",
        "av01.1.13H.08.0.000.01.13.00.1",
        "av01.2.08M.08.0.100.01.01.01.0",
        "av01.0.04M.08.1.110.01.01.01.0",
    ] {
        assert!(supported(s, 4096, 2160));
        assert!(!supported(s, 4097, 16));
        assert!(!supported(s, 0, 10));
    }
    for s in [
        "vp09",
        "av1",
        "av01.0.00M.10",
        "av01.1.10M.12",
        "av01.1.10M.08.0.110.01.01.01.0",
        "av01.0.08M.08.0.110.09.16.09.0",
        "av01.0.08M.08.0.110.09.18.09.0",
        "av01.3.10M.08",
        "av01.0.00H.08",
    ] {
        assert!(!supported(s, 0, 0));
    }
    for bytes in [
        sample!("yuv420p10le"),
        sample!("yuv444p12le"),
        sample!("pq"),
        sample!("hlg"),
        sample!("oversize"),
    ] {
        assert_eq!(av1::inspect(bytes).unwrap_err(), Unsupported);
    }
    let data = sample!("yuv420p");
    assert_eq!(av1::inspect(sample!("untiled")).unwrap_err(), TilesRequired);
    assert!(av1::inspect(sample!("vertical")).unwrap().1);
    for n in 0..data.len() {
        assert!(av1::inspect(&data[..n]).is_err());
    }
    assert!(av1::inspect(&[data, data].concat()).is_err());
}

#[derive(Clone)]
pub(super) struct Pages(Arc<AtomicUsize>);
impl Pages {
    pub fn new(n: usize) -> Self {
        Self(Arc::new(n.into()))
    }
}
impl Budget for Pages {
    fn take(&self, n: u64) -> bool {
        self.0
            .try_update(AcqRel, std::sync::atomic::Ordering::Acquire, |p| {
                p.checked_sub(n as usize)
            })
            .is_ok()
    }
    fn give(&self, n: u64) {
        self.0.fetch_add(n as usize, AcqRel);
    }
}
struct Guest {
    owner: usize,
    bytes: RefCell<Vec<u8>>,
}
impl Memory for Guest {
    fn owner(&self) -> usize {
        self.owner
    }
    fn read(&self, at: u64, len: usize) -> Option<Vec<u8>> {
        Some(self.bytes.borrow().get(at as usize..)?.get(..len)?.to_vec())
    }
    fn write(&self, at: u64, b: &[u8]) -> bool {
        let mut mem = self.bytes.borrow_mut();
        let Some(dst) = mem
            .get_mut(at as usize..)
            .and_then(|s| s.get_mut(..b.len()))
        else {
            return false;
        };
        dst.copy_from_slice(b);
        true
    }
}

struct Test {
    engine: Engine,
    guest: Guest,
    pages: Pages,
}
impl Test {
    // Closing cancels immediately. The worker returns its stack and codec
    // allocations on exit, after any in-flight decoder callback unwinds.
    fn refunded(&self, expected: usize) {
        let start = std::time::Instant::now();
        loop {
            let pages = self.pages.0.load(std::sync::atomic::Ordering::Acquire);
            if pages == expected { return }
            assert!(start.elapsed().as_secs() < 5, "{pages} of {expected} pages returned");
            std::thread::yield_now();
        }
    }

    fn new(pages: usize) -> Self {
        let pages = Pages::new(pages);
        Self {
            engine: Engine::new(pages.clone()),
            guest: Guest {
                owner: 0,
                bytes: RefCell::new(vec![0; 65536]),
            },
            pages,
        }
    }
    fn call(&self, op: u32, a: &[u64]) -> u64 {
        self.engine
            .call(&self.guest, op, a, |_, _, _, _| panic!("unexpected upload"))
    }
    fn configure(&self, d: u64, profile: u32) {
        let codec = format!("av01.{profile}.13M.08");
        assert!(self.guest.write(1, codec.as_bytes()));
        assert_eq!(self.call(2, &[d, 1, codec.len() as u64, 0, 0, 90, 1, 0]), 0);
    }
    fn send(&self, d: u64, bytes: &[u8], key: bool) -> u64 {
        assert!(self.guest.write(64, bytes));
        self.call(
            5,
            &[d, key as u64, (-42i64) as u64, 2000, 64, bytes.len() as u64],
        )
    }
    fn event(&self, d: u64, kind: u64) -> u64 {
        let start = Instant::now();
        loop {
            let ev = self.call(9, &[d]);
            if ev != 0 && ev >> 32 != 3 {
                assert_eq!(ev >> 32, kind, "event {ev:x}");
                return ev as u32 as u64;
            }
            assert!(start.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

#[test]
fn real_frames_copy_clone_upload_and_outlive_the_decoder() {
    for (bytes, profile, format, cw, ch) in [
        (sample!("gray"), 0, 1, 0, 0),
        (sample!("yuv420p"), 0, 2, 33, 25),
        (sample!("yuv422p"), 2, 3, 33, 49),
        (sample!("yuv444p"), 1, 4, 65, 49),
        (sample!("rgb"), 1, 4, 65, 49),
        (sample!("grain"), 0, 2, 33, 25),
    ] {
        let mut t = Test::new(16384);
        let d = t.call(0, &[]);
        t.configure(d, profile);
        assert_eq!(t.send(d, bytes, false) as i64, -(Data as i64));
        assert_eq!(t.send(d, bytes, true), 0);
        assert_eq!(t.call(6, &[d]), 0);
        assert_eq!(t.send(d, bytes, false) as i64, -(Data as i64));
        let f = t.event(d, 1);
        t.event(d, 2);
        assert_eq!(t.call(4, &[d]), 0);
        let clone = t.call(11, &[f]);
        assert_eq!(t.call(12, &[f]), 0);
        assert_eq!(t.call(8, &[d]), 0);
        assert_eq!(t.call(10, &[f, 1]) as i64, -(InvalidState as i64));
        t.guest.owner = 1;
        assert_eq!(t.call(10, &[clone, 1]) as i64, -(InvalidState as i64));
        t.guest.owner = 0;
        assert_eq!(t.call(10, &[clone, 1]), 0);
        let info = t.guest.read(1, 64).unwrap();
        assert_eq!(info[0..8], (-42i64).to_le_bytes());
        assert_eq!(info[8..16], 2000i64.to_le_bytes());
        let words: Vec<u32> = info[16..]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| u32::from_le_bytes(*b))
            .collect();
        assert_eq!(words[..7], [65, 49, 49, 65, format, 90, 1]);
        for (which, n) in [(0, 65 * 49 + 2 * cw * ch), (4, 65 * 49 * 4)] {
            assert_eq!(
                t.call(13, &[clone, which, 1, n - 1]) as i64,
                -(Invalid as i64)
            );
            assert_eq!(t.call(13, &[clone, which, 1, n]), 0);
            let pixels = t.guest.read(1, n as usize).unwrap();
            if which == 4 {
                assert!(pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
                if format == 1 {
                    assert_eq!(pixels[0], pixels[1]);
                } else {
                    assert!(
                        pixels[0] > 210 && pixels[1] < 50 && pixels[2] < 50,
                        "{:?}",
                        &pixels[..4]
                    );
                }
            }
            let plane = if which == 4 {
                4
            } else if cw > 0 {
                2
            } else {
                1
            };
            let result = t.engine.call(
                &t.guest,
                14,
                &[clone, plane, 9, 10],
                |queue, dest, color, p| {
                    let start = if plane == 2 { 65 * 49 } else { 0 };
                    assert_eq!((queue, dest, color), (9, 10, plane == 4));
                    assert_eq!(&pixels[start..start + p.bytes.len()], &p.bytes);
                    true
                },
            );
            assert_eq!(result, 0);
        }
        assert_eq!(t.call(12, &[clone]), 0);
        t.refunded(16384);
    }
}

#[test]
fn four_k_and_memory_limit() {
    for pages in [16384, 256] {
        let t = Test::new(pages);
        let d = t.call(0, &[]);
        t.configure(d, 1);
        assert_eq!(t.send(d, sample!("4k"), true), 0);
        if pages == 256 {
            assert_eq!(t.event(d, 4), Quota as u64);
        } else {
            let f = t.event(d, 1);
            assert_eq!(t.call(10, &[f, 1]), 0);
            assert_eq!(
                t.guest.read(17, 8).unwrap(),
                [4096u32.to_le_bytes(), 2160u32.to_le_bytes()].concat()
            );
            t.call(12, &[f]);
        }
        t.call(8, &[d]);
        t.refunded(pages);
    }
}

#[test]
fn changing_to_one_tile_on_an_inter_frame_fails_before_decode() {
    let t = Test::new(16384);
    let d = t.call(0, &[]);
    t.configure(d, 0);
    assert_eq!(t.send(d, sample!("yuv420p"), true), 0);
    let frame = t.event(d, 1);
    assert_eq!(t.send(d, sample!("untiled-inter"), false), 0);
    assert_eq!(t.event(d, 4), TilesRequired as u64);
    assert_eq!(t.call(12, &[frame]), 0);
    assert_eq!(t.call(8, &[d]), 0);
}

#[test]
fn cancellation_backpressure_and_failure() {
    let t = Test::new(16384);
    let mut decoders = [0; 4];
    for d in &mut decoders {
        *d = t.call(0, &[]);
    }
    let d = decoders[0];
    assert_eq!(t.call(0, &[]) as i64, -(Quota as i64));
    assert_eq!(t.call(6, &[d]) as i64, -(InvalidState as i64));
    assert_eq!(t.call(5, &[d]) as i64, -(Invalid as i64));
    assert_eq!(
        t.call(5, &[d, 1, 0, 0, u64::MAX, 1]) as i64,
        -(Invalid as i64)
    );
    t.configure(d, 0);
    assert!((0..32).any(|_| t.send(d, sample!("yuv420p"), true) as i64 == -(Busy as i64)));
    assert!(t.call(4, &[d]) <= 8);
    assert_eq!(t.call(7, &[d]), 0);
    assert_eq!(t.call(3, &[d]), 0);
    assert_eq!(t.call(4, &[d]), 0);
    assert_eq!(t.call(9, &[d]), 0);
    t.configure(d, 0);
    assert_eq!(t.send(d, sample!("yuv420p10le"), true), 0);
    assert_eq!(t.event(d, 4), Unsupported as u64);
    assert_eq!(t.call(3, &[d]), 2);
    for d in decoders {
        assert_eq!(t.call(8, &[d]), 0);
    }
    t.refunded(16384);
}
