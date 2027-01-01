//! GDB's remote protocol with LLDB's WebAssembly extensions, for a machine
//! made with the launcher's explicit --gdb option.
//!
//! The debugger is wasi-sdk's `lldb`:
//!
//! ```text
//! (lldb) process connect --plugin wasm connect://127.0.0.1:2159
//! ```
//!
//! What it sees is a process of one module (`wasm-0`: the cartridge's
//! program, with its DWARF if the host has `NAME.debug.wasm`) whose threads
//! are the console's CPUs that run: thread 1 is CPU 0. Code is at LLDB's
//! addresses for WebAssembly (the module's file from 0x4000000000000000),
//! the console's RAM at 0.
//!
//! The `gdbstub` crate handles protocol packets. This crate is the target under
//! it and the loop that waits for the debugger or the machine. It uses
//! only `Shared::debug_*`.

use super::Stream;
use crate::{
    Shared,
    debug::{Go, Slot, Stopped, Watch, Why},
};
use gdbstub::arch::lldb::{Encoding, Format, Generic, Register};
use gdbstub::common::{Endianness, Pid, Signal, Tid};
use gdbstub::conn::{Connection, ConnectionExt};
use gdbstub::stub::state_machine::GdbStubStateMachine;
use gdbstub::stub::{DisconnectReason, GdbStub, MultiThreadStopReason};
use gdbstub::target::ext::base::BaseOps;
use gdbstub::target::ext::base::multithread::{
    MultiThreadBase, MultiThreadResume, MultiThreadResumeOps, MultiThreadSchedulerLocking,
    MultiThreadSchedulerLockingOps, MultiThreadSingleStep, MultiThreadSingleStepOps,
};
use gdbstub::target::ext::base::single_register_access::{SingleRegisterAccess, SingleRegisterAccessOps};
use gdbstub::target::ext::breakpoints::{Breakpoints, BreakpointsOps, SwBreakpoint, SwBreakpointOps};
use gdbstub::target::ext::breakpoints::{HwWatchpoint, HwWatchpointOps, WatchKind};
use gdbstub::target::ext::host_info::{HostInfo, HostInfoOps, HostInfoResponse};
use gdbstub::target::ext::libraries::{Libraries, LibrariesOps};
use gdbstub::target::ext::lldb_register_info_override::{
    Callback, CallbackToken, LldbRegisterInfoOverride, LldbRegisterInfoOverrideOps,
};
use gdbstub::target::ext::memory_map::{MemoryMap, MemoryMapOps};
use gdbstub::target::ext::process_info::{ProcessInfo, ProcessInfoOps, ProcessInfoResponse};
use gdbstub::target::ext::wasm::{Wasm, WasmOps};
use gdbstub::target::{Target, TargetError, TargetResult};
use gdbstub_arch::wasm::Wasm as WasmArch;
use gdbstub_arch::wasm::addr::{WasmAddr, WasmAddrType};
use gdbstub_arch::wasm::reg::WasmRegisters;
use gdbstub_arch::wasm::reg::id::WasmRegId;
use std::{sync::Arc, time::Duration};
fn tid(cpu: usize) -> Tid {
    Tid::new(cpu + 1).unwrap()
}

fn cpu(tid: Tid) -> usize {
    tid.get() - 1
}

/// The debugger's address of a place in the module. (LLDB's addresses of
/// WebAssembly have 32 bits of offset; the cartridge module is smaller.)
fn code(offset: u64) -> u64 {
    let offset = u32::try_from(offset).expect("a place in a module");
    WasmAddr::new(WasmAddrType::Object, 0, offset).unwrap().as_raw()
}

struct Machine {
    sh: Arc<Shared>,
    module: Arc<[u8]>,
    /// How each CPU goes at the next resume: unnamed ones go on, or stay if
    /// the debugger locked them.
    actions: Vec<(usize, Go)>,
    locked: bool,
    /// The debugger asked for the stop that is coming.
    interrupting: bool,
    /// The CPU that last stepped: its stop is a step done, not a breakpoint.
    stepped: Option<usize>,
}

impl Machine {
    fn pc(&self, cpu: usize) -> u64 {
        code(self.sh.debug_frames(cpu).first().copied().unwrap_or(0).into())
    }

    fn value(&self, tid: Tid, frame: usize, slot: Slot, buf: &mut [u8]) -> usize {
        match self.sh.debug_value(cpu(tid), frame, slot) {
            Some(bytes) if bytes.len() <= buf.len() => {
                buf[..bytes.len()].copy_from_slice(&bytes);
                bytes.len()
            }
            _ => 0,
        }
    }
}

type Error = String;

impl Target for Machine {
    type Arch = WasmArch;
    type Error = Error;

    fn base_ops(&mut self) -> BaseOps<'_, Self::Arch, Self::Error> {
        BaseOps::MultiThread(self)
    }
    fn support_wasm(&mut self) -> Option<WasmOps<'_, Self>> {
        Some(self)
    }
    fn use_lldb_register_info(&self) -> bool {
        true
    }
    // (Replies as they are, not run-length encoded: `Conn::amend` adds to
    // one.)
    fn use_rle(&self) -> bool {
        false
    }
    fn support_lldb_register_info_override(&mut self) -> Option<LldbRegisterInfoOverrideOps<'_, Self>> {
        Some(self)
    }
    fn support_breakpoints(&mut self) -> Option<BreakpointsOps<'_, Self>> {
        Some(self)
    }
    fn support_libraries(&mut self) -> Option<LibrariesOps<'_, Self>> {
        Some(self)
    }
    fn support_memory_map(&mut self) -> Option<MemoryMapOps<'_, Self>> {
        Some(self)
    }
    fn support_process_info(&mut self) -> Option<ProcessInfoOps<'_, Self>> {
        Some(self)
    }
    fn support_host_info(&mut self) -> Option<HostInfoOps<'_, Self>> {
        Some(self)
    }
}

impl MultiThreadBase for Machine {
    fn read_registers(&mut self, regs: &mut WasmRegisters, tid: Tid) -> TargetResult<(), Self> {
        regs.pc = self.pc(cpu(tid));
        Ok(())
    }

    fn write_registers(&mut self, _regs: &WasmRegisters, _tid: Tid) -> TargetResult<(), Self> {
        Err(TargetError::NonFatal)
    }

    fn read_addrs(&mut self, start: u64, data: &mut [u8], tid: Tid) -> TargetResult<usize, Self> {
        let addr = WasmAddr::from_raw(start).ok_or(TargetError::NonFatal)?;
        let offset = addr.offset() as usize;
        match addr.addr_type() {
            WasmAddrType::Object if addr.module_index() == 0 && offset < self.module.len() => {
                let n = data.len().min(self.module.len() - offset);
                data[..n].copy_from_slice(&self.module[offset..offset + n]);
                Ok(n)
            }
            WasmAddrType::Memory if addr.module_index() == 0 => {
                let mem = self.sh.memory(cpu(tid)).ok_or(TargetError::NonFatal)?;
                let n = if offset < mem.len() {
                    data.len().min(mem.len() - offset)
                } else {
                    data.len()
                };
                if n == 0 || mem.read(offset as u64, &mut data[..n]).is_err() {
                    return Err(TargetError::NonFatal);
                }
                Ok(n)
            }
            _ => Err(TargetError::NonFatal),
        }
    }

    fn write_addrs(&mut self, start: u64, data: &[u8], tid: Tid) -> TargetResult<(), Self> {
        let addr = WasmAddr::from_raw(start).ok_or(TargetError::NonFatal)?;
        match addr.addr_type() {
            WasmAddrType::Memory
                if addr.module_index() == 0
                    && self
                        .sh
                        .memory(cpu(tid))
                        .ok_or(TargetError::NonFatal)?
                        .write(addr.offset() as u64, data)
                        .is_ok() =>
            {
                Ok(())
            }
            _ => Err(TargetError::NonFatal),
        }
    }

    fn list_active_threads(&mut self, thread_is_active: &mut dyn FnMut(Tid)) -> Result<(), Self::Error> {
        let cpus = self.sh.debug_cpus();
        // Before the program begins there is CPU 0 all the same.
        if cpus.is_empty() {
            thread_is_active(tid(0));
        }
        for c in cpus {
            thread_is_active(tid(c));
        }
        Ok(())
    }

    fn support_single_register_access(&mut self) -> Option<SingleRegisterAccessOps<'_, Tid, Self>> {
        Some(self)
    }

    fn support_resume(&mut self) -> Option<MultiThreadResumeOps<'_, Self>> {
        Some(self)
    }
}

impl SingleRegisterAccess<Tid> for Machine {
    fn read_register(&mut self, tid: Tid, reg: WasmRegId, buf: &mut [u8]) -> TargetResult<usize, Self> {
        match reg {
            WasmRegId::Pc => {
                let bytes = self.pc(cpu(tid)).to_le_bytes();
                let n = bytes.len().min(buf.len());
                buf[..n].copy_from_slice(&bytes[..n]);
                Ok(n)
            }
            _ => Err(TargetError::NonFatal),
        }
    }

    fn write_register(&mut self, _tid: Tid, _reg: WasmRegId, _val: &[u8]) -> TargetResult<(), Self> {
        Err(TargetError::NonFatal)
    }
}

impl MultiThreadResume for Machine {
    fn resume(&mut self) -> Result<(), Self::Error> {
        let (actions, locked) = (std::mem::take(&mut self.actions), self.locked);
        self.stepped = actions.iter().find(|a| a.1 == Go::Step).map(|a| a.0);
        self.interrupting = false;
        // While one CPU does a step the others stay where they are, if the
        // debugger named no way for them to go (LLDB does not). When none
        // steps, every CPU goes on: LLDB at times names one thread alone to
        // continue (finishing a step over a call that another CPU's
        // breakpoint interrupted), and a CPU that waits for another would
        // then wait for ever.
        let hold = locked && self.stepped.is_some();
        self.sh.debug_go(|id| match actions.iter().find(|a| a.0 == id) {
            Some(&(_, go)) => Some(go),
            None if hold => None,
            None => Some(Go::On),
        });
        Ok(())
    }

    fn clear_resume_actions(&mut self) -> Result<(), Self::Error> {
        self.actions.clear();
        self.locked = false;
        Ok(())
    }

    fn set_resume_action_continue(&mut self, tid: Tid, _signal: Option<Signal>) -> Result<(), Self::Error> {
        self.actions.push((cpu(tid), Go::On));
        Ok(())
    }

    fn support_single_step(&mut self) -> Option<MultiThreadSingleStepOps<'_, Self>> {
        Some(self)
    }

    fn support_scheduler_locking(&mut self) -> Option<MultiThreadSchedulerLockingOps<'_, Self>> {
        Some(self)
    }
}

impl MultiThreadSingleStep for Machine {
    fn set_resume_action_step(&mut self, tid: Tid, _signal: Option<Signal>) -> Result<(), Self::Error> {
        self.actions.push((cpu(tid), Go::Step));
        Ok(())
    }
}

impl MultiThreadSchedulerLocking for Machine {
    fn set_resume_action_scheduler_lock(&mut self) -> Result<(), Self::Error> {
        self.locked = true;
        Ok(())
    }
}

impl Breakpoints for Machine {
    fn support_hw_watchpoint(&mut self) -> Option<HwWatchpointOps<'_, Self>> {
        Some(self)
    }
    fn support_sw_breakpoint(&mut self) -> Option<SwBreakpointOps<'_, Self>> {
        Some(self)
    }
}

impl Machine {
    fn breakpoint(&mut self, addr: u64, on: bool) -> bool {
        match WasmAddr::from_raw(addr) {
            Some(a) if a.addr_type() == WasmAddrType::Object && a.module_index() == 0 => {
                self.sh.debug_breakpoint(a.offset().into(), on)
            }
            _ => false,
        }
    }
}

impl Machine {
    fn watch(&self, addr: u64, len: u64, kind: WatchKind, add: bool) -> bool {
        let Some(a) = WasmAddr::from_raw(addr) else {
            return false;
        };
        if a.addr_type() != WasmAddrType::Memory || a.module_index() != 0 {
            return false;
        }
        // (The console's watch is a 64-bit address. LLDB's address of
        // WebAssembly memory, `WasmAddr`, has 32 bits of offset, so what it
        // can ask for is in the first 4 GiB.)
        self.sh.debug_watch(
            a.offset().into(),
            len,
            match kind {
                WatchKind::Write => Watch::Write,
                WatchKind::Read => Watch::Read,
                WatchKind::ReadWrite => Watch::Access,
            },
            add,
        )
    }
}

impl HwWatchpoint for Machine {
    fn add_hw_watchpoint(&mut self, addr: u64, len: u64, kind: WatchKind) -> TargetResult<bool, Self> {
        Ok(self.watch(addr, len, kind, true))
    }
    fn remove_hw_watchpoint(&mut self, addr: u64, len: u64, kind: WatchKind) -> TargetResult<bool, Self> {
        Ok(self.watch(addr, len, kind, false))
    }
}

impl SwBreakpoint for Machine {
    fn add_sw_breakpoint(&mut self, addr: u64, _kind: usize) -> TargetResult<bool, Self> {
        Ok(self.breakpoint(addr, true))
    }

    fn remove_sw_breakpoint(&mut self, addr: u64, _kind: usize) -> TargetResult<bool, Self> {
        Ok(self.breakpoint(addr, false))
    }
}

impl LldbRegisterInfoOverride for Machine {
    fn lldb_register_info<'a>(
        &mut self,
        reg_id: usize,
        reg_info: Callback<'a>,
    ) -> Result<CallbackToken<'a>, Self::Error> {
        Ok(match reg_id {
            0 => reg_info.write(Register {
                name: "pc",
                alt_name: Some("pc"),
                bitsize: 64,
                offset: 0,
                encoding: Encoding::Uint,
                format: Format::Hex,
                set: "PC",
                gcc: Some(16),
                dwarf: Some(16),
                generic: Some(Generic::Pc),
                container_regs: None,
                invalidate_regs: None,
            }),
            _ => reg_info.done(),
        })
    }
}

fn part(text: &str, offset: u64, length: usize, buf: &mut [u8]) -> usize {
    let bytes = text.as_bytes();
    let offset = (offset as usize).min(bytes.len());
    let n = (bytes.len() - offset).min(length).min(buf.len());
    buf[..n].copy_from_slice(&bytes[offset..offset + n]);
    n
}

impl Libraries for Machine {
    fn get_libraries(&self, offset: u64, length: usize, buf: &mut [u8]) -> TargetResult<usize, Self> {
        let xml = format!(
            "<library-list><library name=\"wasm-0\"><section address=\"{}\"/></library></library-list>",
            code(0)
        );
        Ok(part(&xml, offset, length, buf))
    }
}

impl MemoryMap for Machine {
    fn memory_map_xml(&self, offset: u64, length: usize, buf: &mut [u8]) -> TargetResult<usize, Self> {
        let xml = format!(
            "<?xml version=\"1.0\"?><!DOCTYPE memory-map SYSTEM \"memory-map.dtd\"><memory-map><memory type=\"rom\" start=\"0x{:x}\" length=\"0x{:x}\"/><memory type=\"ram\" start=\"0x0\" length=\"0x{:x}\"/></memory-map>",
            code(0),
            self.module.len(),
            self.sh.mapped_memory_len().min(u32::MAX as usize)
        );
        Ok(part(&xml, offset, length, buf))
    }
}

impl Wasm for Machine {
    fn wasm_call_stack(&self, tid: Tid, next_pc: &mut dyn FnMut(u64)) -> Result<(), Self::Error> {
        for pc in self.sh.debug_frames(cpu(tid)) {
            next_pc(code(pc.into()));
        }
        Ok(())
    }

    fn read_wasm_local(&self, tid: Tid, frame: usize, local: usize, buf: &mut [u8]) -> Result<usize, Self::Error> {
        Ok(self.value(tid, frame, Slot::Local(local as u32), buf))
    }

    fn read_wasm_stack(&self, tid: Tid, frame: usize, index: usize, buf: &mut [u8]) -> Result<usize, Self::Error> {
        Ok(self.value(tid, frame, Slot::Stack(index as u32), buf))
    }

    fn read_wasm_global(&self, tid: Tid, frame: usize, global: usize, buf: &mut [u8]) -> Result<usize, Self::Error> {
        Ok(self.value(tid, frame, Slot::Global(global as u32), buf))
    }
}

const TRIPLE: &str = "wasm32-unknown-unknown-wasm";

impl HostInfo for Machine {
    fn host_info(&self, write_item: &mut dyn FnMut(&HostInfoResponse<'_>)) -> Result<(), Self::Error> {
        write_item(&HostInfoResponse::Triple(TRIPLE));
        write_item(&HostInfoResponse::Endianness(Endianness::Little));
        write_item(&HostInfoResponse::PointerSize(4));
        Ok(())
    }
}

impl ProcessInfo for Machine {
    fn process_info(&self, write_item: &mut dyn FnMut(&ProcessInfoResponse<'_>)) -> Result<(), Self::Error> {
        write_item(&ProcessInfoResponse::Pid(Pid::new(1).unwrap()));
        write_item(&ProcessInfoResponse::Triple(TRIPLE));
        write_item(&ProcessInfoResponse::Endianness(Endianness::Little));
        write_item(&ProcessInfoResponse::PointerSize(4));
        Ok(())
    }
}

/// The debugger's connection, with what is sent gathered into a packet
/// before it goes (the protocol's writer gives a byte at a time, and LLDB
/// reads the whole program through it) and what comes read as it comes.
struct Conn {
    stream: Stream,
    out: Vec<u8>,
    input: Vec<u8>,
    at: usize,
}

impl Conn {
    /// Bytes that have come, if any have: without waiting unless `wait`.
    fn fill(&mut self, wait: bool) -> std::io::Result<bool> {
        use std::io::Read;
        if self.at < self.input.len() {
            return Ok(true);
        }
        self.stream.set_nonblocking(!wait)?;
        self.input.resize(4096, 0);
        self.at = 0;
        match Read::read(&mut self.stream, &mut self.input) {
            Ok(0) => {
                self.input.clear();
                Err(std::io::ErrorKind::UnexpectedEof.into())
            }
            Ok(n) => {
                self.input.truncate(n);
                Ok(true)
            }
            Err(e) => {
                self.input.clear();
                if e.kind() == std::io::ErrorKind::WouldBlock {
                    Ok(false)
                } else {
                    Err(e)
                }
            }
        }
    }
}

impl Conn {
    fn send(&mut self) -> std::io::Result<()> {
        use std::io::Write;
        if self.out.is_empty() {
            return Ok(());
        }
        self.stream.set_nonblocking(false)?;
        Write::write_all(&mut self.stream, &self.out)?;
        self.out.clear();
        Write::flush(&mut self.stream)
    }

    /// Add `keys` to the stop reply that waits to be sent. (LLDB's own
    /// servers say `reason:breakpoint;` or `reason:trace;` in one, and LLDB
    /// reads a bare SIGTRAP differently: as a signal, once the breakpoint
    /// it was at has gone, which a breakpoint of LLDB's own for a step
    /// does.)
    fn amend(&mut self, keys: &str) {
        let Some(start) = self.out.iter().rposition(|&b| b == b'$') else {
            return;
        };
        if self.out.get(start + 1) != Some(&b'T') || self.out.len() < start + 4 {
            return;
        }
        self.out.truncate(self.out.len() - 3);
        self.out.extend_from_slice(keys.as_bytes());
        let sum = self.out[start + 1..].iter().fold(0u8, |a, &b| a.wrapping_add(b));
        self.out.extend_from_slice(format!("#{sum:02x}").as_bytes());
    }
}

impl Connection for Conn {
    type Error = std::io::Error;

    fn write(&mut self, byte: u8) -> Result<(), Self::Error> {
        self.out.push(byte);
        Ok(())
    }

    fn write_all(&mut self, buf: &[u8]) -> Result<(), Self::Error> {
        self.out.extend_from_slice(buf);
        Ok(())
    }

    // What is written goes when the debugger is next listened to (`send`):
    // a reply is whole by then, and `amend` has had its turn.
    fn flush(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }

    fn on_session_start(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl ConnectionExt for Conn {
    fn read(&mut self) -> Result<u8, Self::Error> {
        self.send()?;
        self.fill(true)?;
        self.at += 1;
        Ok(self.input[self.at - 1])
    }

    fn peek(&mut self) -> Result<Option<u8>, Self::Error> {
        self.send()?;
        Ok(self.fill(false)?.then(|| self.input[self.at]))
    }
}

fn conn_of<'a>(stub: &'a mut GdbStubStateMachine<'_, Machine, Conn>) -> &'a mut Conn {
    match stub {
        GdbStubStateMachine::Idle(s) => s.borrow_conn(),
        GdbStubStateMachine::Running(s) => s.borrow_conn(),
        GdbStubStateMachine::CtrlCInterrupt(s) => s.borrow_conn(),
        GdbStubStateMachine::Disconnected(s) => s.borrow_conn(),
    }
}

/// One debugger, from its connection to its going.
pub(super) fn session(sh: &Arc<Shared>, conn: Stream) -> Result<(), String> {
    let conn = Conn {
        stream: conn,
        out: Vec::new(),
        input: Vec::new(),
        at: 0,
    };
    let module = sh.debug_module().ok_or("no machine to debug")?;
    let module = super::symbols::for_lldb(&module).map_or(module, Arc::from);
    let mut machine = Machine {
        sh: sh.clone(),
        module,
        actions: Vec::new(),
        locked: false,
        interrupting: false,
        stepped: None,
    };
    let trace = std::env::var_os("ZEUS_DEBUG_LOG").is_some();
    let ended = |why: &str| {
        if trace {
            eprintln!("debugger: session over: {why}");
        }
        Ok(())
    };
    // A debugger finds the machine stopped.
    sh.debug_attach();
    sh.debug_stop();
    while sh.debug_poll_asked().is_none() {
        std::thread::sleep(Duration::from_millis(1));
    }
    let said = |e: gdbstub::stub::GdbStubError<Error, std::io::Error>| e.to_string();
    let mut stub = GdbStub::new(conn).run_state_machine(&mut machine).map_err(said)?;
    // A packet that has come and is being given to the protocol.
    let mut packet: std::collections::VecDeque<u8> = Default::default();
    loop {
        stub = match stub {
            GdbStubStateMachine::Idle(mut inner) => {
                if packet.is_empty() {
                    let conn = inner.borrow_conn();
                    let Ok(first) = conn.read() else {
                        return ended("the connection closed");
                    };
                    packet.push_back(first);
                    if first == b'$' {
                        // The rest of it: to its '#' and the two digits after.
                        let mut left = usize::MAX;
                        while left > 0 {
                            let Ok(byte) = conn.read() else {
                                return ended("the connection closed");
                            };
                            packet.push_back(byte);
                            left = if byte == b'#' && left == usize::MAX {
                                2
                            } else {
                                left.saturating_sub((left != usize::MAX) as usize)
                            };
                        }
                        // LLDB asks each thread why it stopped; the protocol
                        // crate knows only the one stop it reported.
                        let body = packet.make_contiguous();
                        let body = &body[1..body.len() - 3];
                        if body.starts_with(b"qWatchpointSupportInfo") {
                            let reply = if body.contains(&b':') { "num:32;" } else { "OK" };
                            let sum = reply.bytes().fold(0u8, |a, b| a.wrapping_add(b));
                            let _ = conn.write_all(format!("${reply}#{sum:02x}").as_bytes());
                            packet.clear();
                            stub = GdbStubStateMachine::Idle(inner);
                            continue;
                        }
                        if let Some(thread) = body.strip_prefix(b"qThreadStopInfo") {
                            let thread = std::str::from_utf8(thread)
                                .ok()
                                .and_then(|t| usize::from_str_radix(t, 16).ok())
                                .unwrap_or(0);
                            let (signal, reason) = match thread.checked_sub(1).and_then(|cpu| sh.debug_why(cpu)) {
                                Some(Why::Breakpoint) => (Signal::SIGTRAP.0, "reason:breakpoint;"),
                                Some(Why::Watch { .. }) => (Signal::SIGTRAP.0, "reason:watchpoint;"),
                                Some(Why::Step) => (Signal::SIGTRAP.0, "reason:trace;"),
                                Some(Why::Trap(_)) => (Signal::SIGSEGV.0, ""),
                                _ => (0, ""),
                            };
                            // With where it is (register 0): LLDB asks this
                            // before it has thrown away the thread's last
                            // PC, and would look for its breakpoint there.
                            let pc: String = machine
                                .pc(thread.saturating_sub(1))
                                .to_le_bytes()
                                .iter()
                                .map(|b| format!("{b:02x}"))
                                .collect();
                            let reply = format!("T{signal:02x}thread:p01.{thread:02x};00:{pc};{reason}");
                            let sum = reply.bytes().fold(0u8, |a, b| a.wrapping_add(b));
                            let _ = conn.write_all(format!("${reply}#{sum:02x}").as_bytes());
                            packet.clear();
                            stub = GdbStubStateMachine::Idle(inner);
                            continue;
                        }
                    }
                }
                let byte = packet.pop_front().unwrap();
                inner.incoming_data(&mut machine, byte).map_err(said)?
            }
            GdbStubStateMachine::Running(mut inner) => {
                // The debugger's next byte, or the machine's next stop.
                match inner.borrow_conn().peek() {
                    Ok(Some(_)) => {
                        let Ok(byte) = inner.borrow_conn().read() else {
                            return ended("the connection closed while the program ran");
                        };
                        inner.incoming_data(&mut machine, byte).map_err(said)?
                    }
                    Err(e) => return ended(&format!("the connection while the program ran: {e}")),
                    Ok(None) => {
                        let stopped = if machine.interrupting {
                            sh.debug_poll_asked()
                        } else {
                            sh.debug_poll()
                        };
                        let Some(stopped) = stopped else {
                            std::thread::sleep(Duration::from_millis(1));
                            stub = GdbStubStateMachine::Running(inner);
                            continue;
                        };
                        let keys = match &stopped {
                            Stopped::Cpu(_, Why::Breakpoint) => "reason:breakpoint;",
                            Stopped::Cpu(_, Why::Watch { .. }) => "reason:watchpoint;",
                            Stopped::Cpu(_, Why::Step) => "reason:trace;",
                            _ => "",
                        };
                        let (cpu, reason) = match stopped {
                            Stopped::Off(code) => {
                                let mut last = inner
                                    .report_stop(&mut machine, MultiThreadStopReason::Exited(code as u8))
                                    .map_err(said)?;
                                let _ = conn_of(&mut last).send();
                                return ended("the console is off");
                            }
                            Stopped::Cpu(cpu, Why::Breakpoint) => (cpu, MultiThreadStopReason::SwBreak(tid(cpu))),
                            Stopped::Cpu(cpu, Why::Watch { addr, kind, pc }) => {
                                eprintln!("debugger: CPU {cpu} {kind:?} watch at {addr:#x}, instruction {pc:#x}");
                                let kind = match kind {
                                    Watch::Read => WatchKind::Read,
                                    Watch::Write => WatchKind::Write,
                                    Watch::Access => WatchKind::ReadWrite,
                                };
                                // One set through this protocol is within its 32 bits
                                // of offset; one that is not is a stop with no address.
                                match u32::try_from(addr)
                                    .ok()
                                    .and_then(|a| WasmAddr::new(WasmAddrType::Memory, 0, a))
                                {
                                    Some(a) => (
                                        cpu,
                                        MultiThreadStopReason::Watch {
                                            tid: tid(cpu),
                                            kind,
                                            addr: a.as_raw(),
                                        },
                                    ),
                                    None => (
                                        cpu,
                                        MultiThreadStopReason::SignalWithThread {
                                            tid: tid(cpu),
                                            signal: Signal::SIGTRAP,
                                        },
                                    ),
                                }
                            }
                            Stopped::Cpu(cpu, Why::Step) => (
                                cpu,
                                MultiThreadStopReason::SignalWithThread {
                                    tid: tid(cpu),
                                    signal: Signal::SIGTRAP,
                                },
                            ),
                            Stopped::Cpu(cpu, Why::Trap(what)) => {
                                eprintln!("debugger: CPU {cpu} stopped: {what}");
                                (
                                    cpu,
                                    MultiThreadStopReason::SignalWithThread {
                                        tid: tid(cpu),
                                        signal: Signal::SIGSEGV,
                                    },
                                )
                            }
                            Stopped::Cpu(cpu, Why::Asked) => (
                                cpu,
                                MultiThreadStopReason::SignalWithThread {
                                    tid: tid(cpu),
                                    signal: Signal::SIGINT,
                                },
                            ),
                        };
                        machine.interrupting = false;
                        let pc = machine.pc(cpu).to_le_bytes();
                        let mut regs = core::iter::once((WasmRegId::Pc, pc.as_slice()));
                        let mut next = inner
                            .report_stop_with_regs(&mut machine, reason, &mut regs)
                            .map_err(said)?;
                        conn_of(&mut next).amend(keys);
                        next
                    }
                }
            }
            GdbStubStateMachine::CtrlCInterrupt(inner) => {
                sh.debug_stop();
                machine.interrupting = true;
                inner
                    .interrupt_handled(&mut machine, None::<MultiThreadStopReason<u64>>)
                    .map_err(said)?
            }
            GdbStubStateMachine::Disconnected(mut inner) => {
                let _ = inner.borrow_conn().send();
                match inner.get_reason() {
                    DisconnectReason::Kill => sh.debug_kill(),
                    _ => {}
                }
                return ended("the debugger left");
            }
        };
    }
}
