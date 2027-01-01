//! The console's side of a debugger, with no network: what stops the CPUs,
//! and what is asked of a stopped CPU.
//!
//! Debug builds instrument the Wasm program with guest stop points.
//! The active CPU parks on its own thread to service debugger requests.
//! Other CPUs stop at the next checkpoint or interruptible device wait.
//! One CPU stopping stops them all.
//!
//! Addresses of code are offsets in the program's module, as WebAssembly's
//! debuggers count them (and DWARF, from the code section's start).

use crate::Cpu;
use crate::Shared;
use std::collections::{BTreeSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
mod watch;
pub use watch::Watch;

/// Why a CPU stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// A breakpoint.
    Breakpoint,
    /// A completed guest access and the module offset that caused it.
    Watch { addr: u64, kind: Watch, pc: u32 },
    /// The one instruction it was asked to do is done.
    Step,
    /// A trap, or a call of the console's that failed: the fault it is
    /// about to be, with the program's frames still there.
    Trap(String),
    /// It was asked to (another CPU stopped, or the debugger said so).
    Asked,
}

/// What the debugger is told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stopped {
    /// Every CPU is stopped; this one is why.
    Cpu(usize, Why),
    /// The console is off, with this code.
    Off(u32),
}

/// How a stopped CPU goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Go {
    /// Until something stops it.
    On,
    /// One instruction of WebAssembly.
    Step,
}

#[derive(Default)]
struct Frame {
    index: u32,
    locals: usize,
    pc: u32,
    values: Vec<u128>,
}

#[derive(Default)]
struct CpuState {
    /// It runs a thread of the program (and has a store).
    live: bool,
    active: bool,
    /// Parked, and why.
    parked: Option<Why>,
    /// Leave the park.
    go: Option<Go>,
}

// Debugging may run several CPUs at once. Do not contend on the stop
// lock (or share a cache line) on every guest instruction.
#[derive(Default)]
#[repr(align(64))]
struct Snapshot {
    frames: Vec<Frame>,
    globals: Vec<u128>,

    hit: Option<Why>,
}

struct State {
    cpus: Vec<CpuState>,
    /// The breakpoints every CPU has: offsets in the module.
    breakpoints: BTreeSet<u32>,
    /// Stops not yet told to the debugger.
    events: VecDeque<(usize, Why)>,
}

pub(crate) struct Debug {
    ranks: Vec<std::sync::atomic::AtomicUsize>,
    watches: std::sync::RwLock<Vec<watch::Range>>,
    watching: AtomicBool,
    state: Mutex<State>,
    snapshots: Vec<Mutex<Snapshot>>,
    breaks: Vec<std::sync::atomic::AtomicU8>,
    pcs: Vec<u32>,
    stepping: Vec<AtomicBool>,
    changed: Condvar,
    /// A stop is wanted: every CPU parks where it next looks.
    stop: AtomicBool,
    /// A debugger is there. Without one nothing stops a CPU but a stop
    /// asked for (a machine that waits for its debugger): a trap is the
    /// fault it would be on any machine.
    attached: AtomicBool,
    /// What a debugger reads as the program: the module with its DWARF if
    /// the host has it, or the cartridge's.
    pub module: Arc<[u8]>,
}

impl Debug {
    pub(crate) fn new(cpus: usize, module: Arc<[u8]>, hold: bool) -> Debug {
        let mut pcs = vec![];
        for section in wasmparser::Parser::new(0).parse_all(&module).flatten() {
            if let wasmparser::Payload::CodeSectionEntry(body) = section
                && let Ok(mut r) = body.get_operators_reader()
            {
                while !r.eof() {
                    let Ok((_, offset)) = r.read_with_offset() else { break };
                    pcs.push(offset as u32);
                }
            }
        }
        Debug {
            ranks: (0..cpus).map(|i| std::sync::atomic::AtomicUsize::new(i)).collect(),
            pcs,
            stepping: (0..cpus).map(|_| AtomicBool::new(false)).collect(),
            watches: Default::default(),
            watching: AtomicBool::new(false),
            snapshots: (0..cpus).map(|_| Mutex::default()).collect(),
            breaks: (0..module.len().div_ceil(8)).map(|_| Default::default()).collect(),
            state: Mutex::new(State {
                cpus: (0..cpus).map(|_| CpuState::default()).collect(),
                breakpoints: BTreeSet::new(),
                events: VecDeque::new(),
            }),
            changed: Condvar::new(),
            stop: AtomicBool::new(hold),
            attached: AtomicBool::new(false),
            module,
        }
    }

    pub(crate) fn stop_wanted(&self) -> bool {
        self.stop.load(Relaxed)
    }
}

pub(crate) fn needed(cpu: &Cpu, pc: u32) -> bool {
    let Some(d) = &cpu.shared.debug else { return false };
    d.stop_wanted()
        || d.watching.load(Relaxed)
        || d.stepping[cpu.id].load(Relaxed)
        || d.breaks[pc as usize / 8].load(Relaxed) & (1 << (pc % 8)) != 0
}

/// Only the reencoder can reference this import. The CPU thread owns
/// the live values. The remote debugger only sees a parked snapshot.
pub(crate) fn trace(cpu: &Cpu, action: u32, index: u32, value: u128) -> u32 {
    let Some(debug) = &cpu.shared.debug else { return 0 };
    let mut snapshot = debug.snapshots[cpu.id].lock().unwrap();
    match action {
        0 => {
            let locals = value as usize;
            snapshot.frames.push(Frame {
                index,
                locals,
                values: vec![0; locals],
                pc: 0,
            });
            return snapshot.frames.len() as u32;
        }
        1 => {
            if let Some(slot) = snapshot
                .frames
                .last_mut()
                .and_then(|frame| frame.values.get_mut(index as usize))
            {
                *slot = value;
            }
        }
        2 => {
            if snapshot.globals.len() <= index as usize {
                snapshot.globals.resize(index as usize + 1, 0);
            }
            snapshot.globals[index as usize] = value;
        }
        3 => {
            snapshot.frames.truncate(value as usize);
            let frame = snapshot.frames.last_mut().unwrap();
            let hit = debug.hit(frame);
            frame.pc = index;
            frame.values.truncate(frame.locals);
            snapshot.hit = hit;
        }
        4 => snapshot.frames.last_mut().unwrap().values.push(value),
        5 => {
            drop(snapshot);
            stop_at(cpu, index);
        }
        6 => {
            snapshot.frames.pop();
        }
        7 => snapshot.frames.truncate(value as usize),
        _ => {}
    }
    0
}
fn stop_at(cpu: &Cpu, pc: u32) {
    let sh = &cpu.shared;
    let debug = sh.debug.as_ref().unwrap();
    let id = cpu.id;
    let mut snapshot = debug.snapshots[id].lock().unwrap();
    let hit = snapshot.hit.take();
    let why = if let Some(hit) = hit.filter(|_| debug.attached.load(Relaxed)) {
        hit
    } else if debug.stop_wanted() {
        Why::Asked
    } else if !debug.attached.load(Relaxed) {
        return;
    } else if debug.stepping[id].swap(false, Relaxed) {
        Why::Step
    } else if debug.breaks[pc as usize / 8].load(Relaxed) & (1 << (pc % 8)) != 0 {
        Why::Breakpoint
    } else {
        return;
    };
    drop(snapshot);
    // An all-stop interrupt can park us at LLDB's temporary breakpoint
    // before it is our turn to report it. Recheck on resume. LLDB may
    // have removed it to step another CPU, then put it back.
    let mut reason = why;
    while park(sh, id, reason)
        && !debug.stepping[id].load(Relaxed)
        && debug.attached.load(Relaxed)
        && !sh.done.load(Relaxed)
        && debug.breaks[pc as usize / 8].load(Relaxed) & (1 << (pc % 8)) != 0
    {
        reason = Why::Breakpoint;
    }
}

pub(crate) fn begin(cpu: &mut Cpu) {
    let sh = &cpu.shared;
    let Some(debug) = &sh.debug else { return };
    let mut state = debug.state.lock().unwrap();
    if cpu.helper {
        cpu.id = (64..128).find(|i| !state.cpus[*i].live).expect("bounded guest count");
    }
    let id = cpu.id;
    debug.ranks[id].store(cpu.rank, Relaxed);
    *debug.snapshots[id].lock().unwrap() = Snapshot::default();
    state.cpus[id] = CpuState {
        live: true,
        ..Default::default()
    };
}

pub(crate) fn trap(sh: &Arc<Shared>, id: usize, e: &anyhow::Error) {
    if sh.debug.as_ref().is_some_and(|d| d.attached.load(Relaxed)) {
        park(sh, id, Why::Trap(e.root_cause().to_string()));
    }
}

/// CPU `id`'s thread of the program is over.
pub(crate) fn end(sh: &Shared, id: usize) {
    if let Some(debug) = &sh.debug {
        debug.state.lock().unwrap().cpus[id] = CpuState::default();
        debug.changed.notify_all();
    }
}

/// Returns true for an interrupted CPU whose current instruction has
/// not yet had a chance to report its own breakpoint.
fn park(sh: &Arc<Shared>, id: usize, mut why: Why) -> bool {
    let debug = sh.debug.as_ref().unwrap();
    let mut state = debug.state.lock().unwrap();
    // Two CPUs can arrive between testing stop_wanted and taking this
    // lock. Only the first event is delivered by debug_poll.
    if why == Why::Breakpoint && !state.events.is_empty() {
        why = Why::Asked;
    }
    let interrupted = why == Why::Asked;
    if why != Why::Asked {
        state.events.push_back((id, why.clone()));
        drop(state);
        sh.debug_stop();
        state = debug.state.lock().unwrap();
    }
    // Mark a pause only once execution has reached the requested stop.
    // A late attach between turns still needs the launcher to send the next frame.
    if !debug.stop_wanted() {
        return false;
    }
    sh.tools.pause(sh, true);
    state.cpus[id].parked = Some(why);
    debug.changed.notify_all();
    loop {
        if let Some(go) = state.cpus[id].go.take() {
            debug.stepping[id].store(go == Go::Step, Release);
            break;
        }
        // The machine is being taken apart: nobody is left to say go.
        if sh.done.load(Relaxed) {
            state.cpus[id].parked = None;
            break;
        }
        state = debug.changed.wait_timeout(state, Duration::from_millis(50)).unwrap().0;
    }
    debug.changed.notify_all();
    interrupted
}

/// Decode widths only on a debugger read. v128 remains sixteen bytes.
fn width(module: &[u8], frame: &Frame, slot: Slot) -> Option<usize> {
    use wasmparser::{Parser, Payload, ValType, ValidPayload, Validator};
    fn bytes(t: ValType) -> usize {
        match t {
            ValType::I64 | ValType::F64 => 8,
            ValType::V128 => 16,
            _ => 4,
        }
    }
    let mut validator = Validator::new();
    for p in Parser::new(0).parse_all(module) {
        let p = p.ok()?;
        if let (Payload::GlobalSection(globals), Slot::Global(i)) = (&p, slot) {
            return Some(bytes(
                globals.clone().into_iter().nth(i as usize)?.ok()?.ty.content_type,
            ));
        }
        if let ValidPayload::Func(f, b) = validator.payload(&p).ok()? {
            if f.index != frame.index {
                continue;
            }
            let mut v = f.into_validator(Default::default());
            let mut r = b.get_binary_reader();
            v.read_locals(&mut r).ok()?;
            match slot {
                Slot::Local(i) => return Some(bytes(v.get_local_type(i)?)),
                Slot::Stack(i) => {
                    let mut ops = wasmparser::OperatorsReader::new(r);
                    while !ops.eof() {
                        let (op, pc) = ops.read_with_offset().ok()?;
                        if pc == frame.pc as u64 {
                            let depth = v.operand_stack_height().checked_sub(i + 1)?;
                            return Some(bytes(v.get_operand_type(depth as usize)??));
                        }
                        v.op(pc, &op).ok()?;
                    }
                }
                _ => {}
            }
        }
    }
    None
}

/// Which of a frame's values is asked for.
#[derive(Clone, Copy, Debug)]
pub enum Slot {
    Local(u32),
    /// The operand stack, from its bottom.
    Stack(u32),
    Global(u32),
}

impl Shared {
    /// Ask every CPU to stop. They park one by one: `debug_poll` says when
    /// all have.
    pub fn debug_stop(&self) {
        let Some(debug) = &self.debug else { return };
        debug.stop.store(true, SeqCst);
    }

    pub(crate) fn memory(&self, id: usize) -> Option<crate::SharedMemory> {
        let rank = self.debug.as_ref()?.ranks.get(id)?.load(Relaxed);
        self.program.get()?.memories().get(rank).cloned()
    }
    pub(crate) fn mapped_memory_len(&self) -> usize {
        self.program
            .get()
            .map_or(0, |p| p.memories().iter().map(|m| m.len()).max().unwrap_or(0))
    }
    fn power_off_code(&self) -> Option<u32> {
        self.done.load(Acquire).then_some(0)
    }
    /// The debugger asked for a stop (`debug_stop`) and nothing else
    /// happened: say so once every CPU is parked.
    pub fn debug_poll_asked(&self) -> Option<Stopped> {
        let debug = self.debug.as_ref()?;
        if let Some(stopped) = self.debug_poll() {
            return Some(stopped);
        }
        let state = debug.state.lock().unwrap();
        let all = state.cpus.iter().any(|c| c.parked.is_some())
            && debug.stop_wanted()
            && state.cpus.iter().all(|c| !c.active || c.parked.is_some());
        let first = state.cpus.iter().position(|c| c.parked.is_some()).unwrap_or(0);
        drop(state);
        all.then_some(Stopped::Cpu(first, Why::Asked))
    }

    /// What has happened, if anything has: a CPU stopped (and by now every
    /// other has too), or the console went off.
    pub fn debug_poll(&self) -> Option<Stopped> {
        let debug = self.debug.as_ref()?;
        if let Some(code) = self.power_off_code() {
            return Some(Stopped::Off(code));
        }
        let mut state = debug.state.lock().unwrap();
        if state.events.is_empty() {
            return None;
        }
        if state.cpus.iter().any(|c| c.active && c.parked.is_none()) {
            drop(state);
            return None;
        }
        let (cpu, why) = state.events.pop_front().unwrap();
        // CPUs that came to a breakpoint of their own on the way are
        // stopped there, and say so when asked (`debug_why`).
        state.events.clear();
        Some(Stopped::Cpu(cpu, why))
    }

    /// Let the parked CPUs go: each as `how` says (None: it stays parked).
    pub fn debug_go(&self, how: impl Fn(usize) -> Option<Go>) {
        let Some(debug) = &self.debug else { return };
        let mut state = debug.state.lock().unwrap();
        debug.stop.store(false, SeqCst);
        self.tools.pause(self, false);
        for (id, cpu) in state.cpus.iter_mut().enumerate() {
            if cpu.live && cpu.parked.is_some() {
                cpu.go = how(id);
                // From now it runs, though its thread has yet to wake: a
                // stop that comes first waits for it to park again.
                if cpu.go.is_some() {
                    cpu.parked = None;
                }
            }
        }
        debug.changed.notify_all();
    }

    /// Why CPU `id` is where it is, if it is parked: its own reason, which
    /// is another CPU's stop for all but one (`Why::Asked`).
    pub fn debug_why(&self, id: usize) -> Option<Why> {
        let debug = self.debug.as_ref()?;
        debug.state.lock().unwrap().cpus.get(id)?.parked.clone()
    }

    /// The CPUs that run a thread of the program.
    pub fn debug_cpus(&self) -> Vec<usize> {
        let Some(debug) = &self.debug else { return Vec::new() };
        let state = debug.state.lock().unwrap();
        (0..state.cpus.len()).filter(|&id| state.cpus[id].live).collect()
    }

    pub fn debug_frames(&self, id: usize) -> Vec<u32> {
        let Some(d) = &self.debug else { return vec![] };
        let state = d.state.lock().unwrap();
        let Some(_) = state.cpus.get(id).filter(|c| c.parked.is_some()) else {
            return vec![];
        };
        let cpu = d.snapshots[id].lock().unwrap();
        cpu.frames
            .iter()
            .rev()
            .enumerate()
            .map(|(i, f)| {
                // LLDB places the step-out breakpoint at the parent's return PC.
                if i == 0 {
                    f.pc
                } else {
                    d.pcs
                        .get(d.pcs.partition_point(|p| *p <= f.pc))
                        .copied()
                        .unwrap_or(f.pc)
                }
            })
            .collect()
    }

    pub fn debug_value(&self, id: usize, depth: usize, slot: Slot) -> Option<Vec<u8>> {
        let d = self.debug.as_ref()?;
        let state = d.state.lock().unwrap();
        state.cpus.get(id).filter(|c| c.parked.is_some())?;
        let c = d.snapshots[id].lock().unwrap();
        let f = c.frames.iter().rev().nth(depth)?;
        let value = match slot {
            Slot::Local(i) if (i as usize) < f.locals => f.values.get(i as usize)?,
            Slot::Stack(i) => f.values.get(f.locals + i as usize)?,
            Slot::Global(i) => c.globals.get(i as usize)?,
            _ => return None,
        };
        Some(value.to_le_bytes()[..width(&d.module, f, slot)?].to_vec())
    }

    pub fn debug_breakpoint(&self, pc: u32, on: bool) -> bool {
        let Some(d) = &self.debug else { return false };
        let Some(&pc) = d.pcs.get(d.pcs.partition_point(|p| *p < pc)) else {
            return false;
        };
        let mut state = d.state.lock().unwrap();
        let byte = &d.breaks[pc as usize / 8];
        let mask = 1 << (pc % 8);
        if on {
            state.breakpoints.insert(pc);
            byte.fetch_or(mask, SeqCst);
        } else {
            state.breakpoints.remove(&pc);
            byte.fetch_and(!mask, SeqCst);
        }
        true
    }

    pub fn debug_module(&self) -> Option<Arc<[u8]>> {
        Some(self.debug.as_ref()?.module.clone())
    }

    /// The debugger ends the program: the console goes off.
    pub fn debug_kill(&self) {
        self.finish();
        self.debug_go(|_| Some(Go::On));
    }

    /// A debugger is there: from now breakpoints, steps and traps stop the
    /// machine.
    pub fn debug_attach(&self) {
        if let Some(debug) = &self.debug {
            debug.attached.store(true, SeqCst);
        }
    }

    /// The debugger is gone: no breakpoints, and every CPU goes on.
    pub fn debug_detach(&self) {
        let Some(debug) = &self.debug else { return };
        debug.attached.store(false, SeqCst);
        debug.watches.write().unwrap().clear();
        debug.watching.store(false, SeqCst);
        let all: Vec<u32> = debug.state.lock().unwrap().breakpoints.iter().copied().collect();
        for pc in all {
            self.debug_breakpoint(pc, false);
        }
        debug.state.lock().unwrap().events.clear();
        self.debug_go(|_| Some(Go::On));
    }
}

pub(crate) struct Active<'a>(&'a Debug, usize);
impl Drop for Active<'_> {
    fn drop(&mut self) {
        self.0.state.lock().unwrap().cpus[self.1].active = false;
    }
}
pub(crate) fn enter(sh: &Shared, id: usize) -> Option<Active<'_>> {
    let d = sh.debug.as_ref()?;
    d.state.lock().unwrap().cpus[id].active = true;
    d.snapshots[id].lock().unwrap().frames.clear();
    Some(Active(d, id))
}

/// Blocked guest imports cannot execute Wasm. Count them as quiescent
/// so a breakpoint on another CPU never waits for an input or a barrier.
pub(crate) struct Waiting<'a>(&'a Shared, usize);
impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        let d = self.0.debug.as_ref().unwrap();
        let mut state = d.state.lock().unwrap();
        state.cpus[self.1].active = true;
    }
}
pub(crate) fn waiting(sh: &Shared, id: usize) -> Option<Waiting<'_>> {
    let d = sh.debug.as_ref()?;
    d.state.lock().unwrap().cpus[id].active = false;
    Some(Waiting(sh, id))
}
