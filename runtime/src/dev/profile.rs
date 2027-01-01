//! V8 guest samples. The sampler asks the isolate for a stack at a safe
//! point. Never remember machine addresses across tier changes or GC.
#[path = "source_map.rs"]
mod source_map;
use super::symbols::{Frame, Symbols};
use std::{
    collections::HashMap,
    sync::{
        Arc, Condvar, Mutex, Weak,
        atomic::{AtomicBool, Ordering::*},
    },
    time::Duration,
};

#[derive(Clone, Debug)]
pub struct Stack {
    pub cpu: usize,
    pub samples: u64,
    pub places: Vec<u32>,
}

#[derive(Default)]
pub(crate) struct Locations {
    pub offsets: Vec<(u32, u32)>,
    pub names: Vec<(u32, String)>,
    pub first: Vec<u32>,
    sources: HashMap<String, source_map::Sources>,
}
impl Locations {
    pub fn load_map(&mut self, name: &str, bytes: &[u8]) {
        if let Some(sources) = source_map::Sources::parse(bytes) {
            self.sources.insert(name.into(), sources);
        }
    }
    pub fn original(&self, column: u32) -> Option<(u32, &str)> {
        let i = self.offsets.partition_point(|(pc, _)| *pc <= column).checked_sub(1)?;
        let (start, original) = self.offsets[i];
        let offset = original.saturating_add(column - start);
        let n = self.names.partition_point(|(pc, _)| *pc <= offset).checked_sub(1)?;
        Some((offset.max(self.first[n]), &self.names[n].1))
    }
}
#[derive(Default)]
struct Counts {
    sites: HashMap<(String, String, u32, u32), u32>,
    frames: Vec<(Frame, Option<u32>)>,
    stacks: HashMap<(usize, Vec<u32>), u64>,
    totals: HashMap<u32, u64>,
    collected: u64,
}
struct Thread {
    cpu: usize,
    handle: Weak<v8::IsolateHandle>,
    pending: AtomicBool,
    counts: Arc<Mutex<Counts>>,
    locations: Arc<Locations>,
    always: bool,
    collecting: Arc<AtomicBool>,
}
pub(crate) struct Profile {
    pub always: bool,
    pub hz: u32,
    pub(super) locations: Arc<Locations>,
    counts: Arc<Mutex<Counts>>,
    threads: Mutex<Vec<Weak<Thread>>>,
    collecting: Arc<AtomicBool>,
    stop: AtomicBool,
    changed: Condvar,
}

impl Profile {
    pub fn new(locations: Arc<Locations>, hz: Option<u32>) -> Self {
        Self {
            always: hz.is_some(),
            hz: hz.unwrap_or(1000).clamp(1, 10000),
            locations,
            counts: Default::default(),
            threads: Default::default(),
            collecting: Default::default(),
            stop: AtomicBool::new(false),
            changed: Condvar::new(),
        }
    }
    pub fn attach(&self, isolate: &mut v8::OwnedIsolate, cpu: usize, handle: &Arc<v8::IsolateHandle>) {
        let state = Arc::new(Thread {
            cpu,
            handle: Arc::downgrade(handle),
            pending: AtomicBool::new(false),
            counts: self.counts.clone(),
            locations: self.locations.clone(),
            always: self.always,
            collecting: self.collecting.clone(),
        });
        self.threads.lock().unwrap().push(Arc::downgrade(&state));
        isolate.set_slot(state);
        isolate.use_detailed_source_positions_for_profiling();
    }
    pub fn run(&self) {
        let interval = Duration::from_secs_f64(1. / self.hz as f64);
        let mut threads = self.threads.lock().unwrap();
        while !self.stop.load(Acquire) {
            if !self.always && !self.collecting.load(Acquire) {
                threads = self.changed.wait(threads).unwrap();
                continue;
            }
            threads.retain(|weak| {
                let Some(t) = weak.upgrade() else { return false };
                let Some(handle) = t.handle.upgrade() else { return false };
                if !t.pending.swap(true, AcqRel) {
                    handle.request_interrupt(sample, std::ptr::null_mut());
                }
                true
            });
            threads = self.changed.wait_timeout(threads, interval).unwrap().0;
        }
    }
    pub fn stop(&self) {
        let _lock = self.threads.lock().unwrap();
        self.stop.store(true, Release);
        self.changed.notify_one();
    }
    pub fn collect(&self, on: bool) {
        let _lock = self.threads.lock().unwrap();
        self.collecting.store(on, Release);
        self.changed.notify_one();
    }
    pub fn take(&self) -> Vec<Stack> {
        self.counts
            .lock()
            .unwrap()
            .stacks
            .drain()
            .map(|((cpu, places), samples)| Stack { cpu, places, samples })
            .collect()
    }
    pub fn frames(&self, place: u32, symbols: Option<&Symbols>) -> Vec<Frame> {
        let Some((site, offset)) = self.counts.lock().unwrap().frames.get(place as usize).cloned() else {
            return vec![Frame::default()];
        };
        if let (Some(symbols), Some(offset)) = (symbols, offset) {
            let mut frames = symbols.frames(offset as usize);
            if let Some(last) = frames.last_mut() {
                if last.function.is_none() {
                    last.function = site.function;
                }
                return frames;
            }
        }
        vec![site]
    }
    pub fn report(&self, symbols: Option<&Symbols>, most: usize) -> String {
        use std::fmt::Write;
        let mut totals: Vec<_> = self
            .counts
            .lock()
            .unwrap()
            .totals
            .iter()
            .map(|(&p, &n)| (n, p))
            .collect();
        totals.sort_unstable_by(|a, b| b.cmp(a));
        let count = totals.iter().map(|x| x.0).sum::<u64>();
        let mut out = format!("profile: {count} V8 guest samples at {} Hz\n", self.hz);
        for (n, p) in totals.into_iter().take(most) {
            let frames = self.frames(p, symbols);
            let f = &frames[0];
            let _ = writeln!(
                out,
                "{:6.2}% {n:8}  {}  {}:{}",
                100.0 * n as f64 / count as f64,
                f.function.as_deref().unwrap_or("?"),
                f.file.as_deref().unwrap_or(""),
                f.line
            );
        }
        out
    }
}

extern "C" fn sample(mut ptr: v8::UnsafeRawIsolatePtr, _: *mut std::ffi::c_void) {
    // SAFETY: V8 runs this on the owner thread while the isolate is live.
    // No JS is evaluated. All handles are local to this callback.
    let isolate = unsafe { v8::Isolate::ref_from_raw_isolate_ptr_mut(&mut ptr) };
    let Some(t) = isolate.get_slot::<Arc<Thread>>().cloned() else {
        return;
    };
    t.pending.store(false, Release);
    if !t.always && !t.collecting.load(Acquire) {
        return;
    }
    v8::scope!(let scope,isolate);
    let Some(global) = scope.get_slot::<v8::Global<v8::Context>>() else {
        return;
    };
    let ctx = v8::Local::new(scope, global);
    let scope = &mut v8::ContextScope::new(scope, ctx);
    let Some(stack) = v8::StackTrace::current_stack_trace(scope, 128) else {
        return;
    };
    let mut sites = vec![];
    for n in 0..stack.get_frame_count() {
        let Some(f) = stack.get_frame(scope, n) else { continue };
        let column = f.get_column().saturating_sub(1) as u32;
        if f.is_wasm() {
            if let Some((pc, name)) = t.locations.original(column) {
                sites.push((name.to_owned(), String::new(), 0, pc));
            }
        } else if t.locations.names.is_empty() {
            let file = f
                .get_script_name_or_source_url(scope)
                .map(|s| s.to_rust_string_lossy(scope))
                .unwrap_or_default();
            if file.is_empty() {
                continue;
            }
            let function = f
                .get_function_name(scope)
                .map(|s| s.to_rust_string_lossy(scope))
                .unwrap_or_else(|| "(anonymous)".into());
            let line = f.get_line_number() as u32;
            let (file, line) = t
                .locations
                .sources
                .get(&file)
                .and_then(|map| map.source(line, column))
                .map(|(s, n)| (s.to_owned(), n))
                .unwrap_or((file, line));
            sites.push((function, file, line, column));
        }
    }
    if sites.is_empty() {
        return;
    }
    let mut c = t.counts.lock().unwrap();
    let mut places = Vec::with_capacity(sites.len());
    for site in sites {
        let place = if let Some(p) = c.sites.get(&site) {
            *p
        } else {
            if c.frames.len() >= 32768 {
                return;
            }
            let id = c.frames.len() as u32;
            let (name, file, line, pc) = site.clone();
            let offset = file.is_empty().then_some(pc);
            c.frames.push((
                Frame {
                    function: Some(name),
                    file: (!file.is_empty()).then_some(file),
                    line: line.into(),
                },
                offset,
            ));
            c.sites.insert(site, id);
            id
        };
        places.push(place);
    }
    if t.always {
        *c.totals.entry(places[0]).or_default() += 1;
    }
    if t.collecting.load(Acquire) && c.stacks.len() < 16384 {
        c.collected += 1;
        *c.stacks.entry((t.cpu, places)).or_default() += 1;
    }
}
