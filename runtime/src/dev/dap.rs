//! DAP over a launcher-owned byte pipe. Preserve addresses as strings all
//! the way to the client, with optional 1-based thread prefix for each rank.
use super::{Stream, symbols::Symbols};
use crate::{
    Shared,
    debug::{Go, Slot, Stopped, Watch, Why},
};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use serde_json::{Value as V, json};
use std::{
    collections::HashMap,
    io::{self, Read, Write},
    sync::Arc,
    time::Duration,
};
fn address(s: &str) -> Result<u64> {
    Ok(if let Some(s) = s.strip_prefix("0x") {
        u64::from_str_radix(s, 16)?
    } else {
        s.parse()?
    })
}
fn reference(s: &str, default: usize, offset: i64) -> Result<(usize, u64)> {
    let (id, addr) = if let Some((id, addr)) = s.split_once(':') {
        (id.parse::<usize>()?.checked_sub(1).context("thread")?, addr)
    } else {
        (default, s)
    };
    Ok((
        id,
        address(addr)?.checked_add_signed(offset).context("address overflow")?,
    ))
}
fn part(s: &str) -> &str {
    s.rsplit(['/', '\\']).next().unwrap_or(s)
}
fn packet(b: &mut Vec<u8>) -> Result<Option<V>> {
    let Some(h) = b.windows(4).position(|w| w == b"\r\n\r\n") else {
        ensure!(b.len() < 4096, "bad header");
        return Ok(None);
    };
    let len = std::str::from_utf8(&b[..h])?
        .lines()
        .find_map(|l| l.strip_prefix("Content-Length:"))
        .context("bad DAP request")?
        .trim()
        .parse::<usize>()?;
    ensure!(len <= 2 << 20, "request too large");
    if b.len() < h + 4 + len {
        return Ok(None);
    }
    let v = serde_json::from_slice(&b[h + 4..h + 4 + len])?;
    b.drain(..h + 4 + len);
    Ok(Some(v))
}
struct Adapter<'a> {
    sh: &'a Shared,
    stream: Stream,
    seq: u64,
    symbols: Option<Symbols>,
    breaks: HashMap<String, Vec<u32>>,
    watches: Vec<(u64, u64, Watch)>,
    attached: bool,
    configured: bool,
    stopped: bool,
    entry: bool,
    focus: usize,
    step: Option<(usize, usize, u64, bool)>,
}
impl Adapter<'_> {
    fn send(&mut self, mut obj: V) -> Result<()> {
        self.seq += 1;
        obj["seq"] = self.seq.into();
        let body = serde_json::to_vec(&obj)?;
        write!(&mut self.stream, "Content-Length: {}\r\n\r\n", body.len())?;
        self.stream.write_all(&body)?;
        Ok(())
    }
    fn event(&mut self, name: &str, body: V) -> Result<()> {
        self.send(json!({"type":"event","event":name,"body":body}))
    }
    fn poll(&mut self) -> Result<()> {
        if !self.configured || self.stopped {
            return Ok(());
        }
        let Some(event) = self.sh.debug_poll_asked() else {
            return Ok(());
        };
        let Stopped::Cpu(id, why) = event else {
            self.stopped = true;
            return self.event("terminated", json!({}));
        };
        if let Some((cpu, depth, line, out)) = self.step
            && id == cpu
            && why == Why::Step
        {
            let pcs = self.sh.debug_frames(id);
            let now = pcs.first().and_then(|pc| self.location(*pc)).map_or(0, |f| f.line);
            if pcs.len() > depth || (pcs.len() == depth && (out || line != 0 && now == line)) {
                self.sh.debug_go(|i| (i == id).then_some(Go::Step));
                return Ok(());
            }
        }
        self.step = None;
        self.stopped = true;
        self.focus = id;
        let reason = match why {
            Why::Breakpoint => "breakpoint",
            Why::Trap(_) => "exception",
            Why::Watch { .. } => "data breakpoint",
            Why::Step => "step",
            Why::Asked if self.entry => "entry",
            Why::Asked => "pause",
        };
        self.entry = false;
        self.event(
            "stopped",
            json!({"reason":reason,"threadId":id+1,"allThreadsStopped":true,"description":format!("{why:?}")}),
        )
    }
    fn location(&self, pc: u32) -> Option<super::symbols::Frame> {
        self.symbols.as_ref()?.frames(pc as usize).into_iter().next()
    }
    fn source_pc(&self, path: &str, line: u64) -> Option<(u32, u64)> {
        let s = self.symbols.as_ref()?;
        s.context
            .find_location_range(0, s.code.len() as u64)
            .ok()?
            .filter_map(|(a, _, loc)| {
                let l = u64::from(loc.line?);
                let name = loc.file?;
                (l >= line && part(name) == part(path)).then_some(((a + s.code.start as u64) as u32, l))
            })
            .min_by_key(|&(pc, l)| (l, pc))
    }
    fn request(&mut self, cmd: &str, a: &V) -> Result<V> {
        let sh = self.sh;
        let tid = a["threadId"].as_u64().unwrap_or(self.focus as u64 + 1);
        ensure!((1..=128).contains(&tid), "bad thread");
        let id = tid as usize - 1;
        let list = || a["breakpoints"].as_array().map_or(&[][..], |v| &v[..]);
        match cmd {
            "initialize" => {
                return Ok(
                    json!({"supportsConfigurationDoneRequest":true,"supportsReadMemoryRequest":true,"supportsWriteMemoryRequest":true,"supportsInstructionBreakpoints":true,"supportsDataBreakpoints":true,"supportsSteppingGranularity":true,"supportsTerminateRequest":true,"supportsExceptionInfoRequest":true}),
                );
            }
            "attach" | "launch" => {
                sh.debug_attach();
                sh.debug_stop();
                self.attached = true;
            }
            "configurationDone" => {
                ensure!(self.attached, "attach first");
                self.configured = true;
            }
            "threads" => {
                return Ok(
                    json!({"threads":sh.debug_cpus().into_iter().map(|i|json!({"id":i+1,"name":format!("Zeus thread {}",i+1)})).collect::<Vec<_>>()}),
                );
            }
            "stackTrace" => {
                let pcs = sh.debug_frames(id);
                let frames:Vec<_>=pcs.iter().enumerate().map(|(i,&pc)|{
                let loc=self.location(pc).unwrap_or_default();
                let mut v=json!({"id":(i+1)*128+id,"name":loc.function.unwrap_or_else(||format!("wasm 0x{pc:x}")),"line":loc.line.max(1),"column":1,"instructionPointerReference":format!("0x{pc:x}")});
                if let Some(file)=loc.file{v["source"]=json!({"name":part(&file),"path":file});}v
            }).collect();
                return Ok(json!({"stackFrames":frames,"totalFrames":frames.len()}));
            }
            "scopes" => {
                let n = a["frameId"].as_u64().context("frame")?;
                ensure!(n < 1 << 28, "frame out of range");
                return Ok(
                    json!({"scopes":vec!["Locals","Globals","Operand stack"].iter().enumerate().map(|(i,name)|json!({"name":name,"expensive":false,"variablesReference":n*4+i as u64+1})).collect::<Vec<_>>() }),
                );
            }
            "variables" => {
                let r = a["variablesReference"].as_u64().context("reference")? as usize;
                let id = r / 4 % 128;
                let depth = (r / 512).checked_sub(1).context("frame")?;
                let mut vars = vec![];
                for i in 0..256 {
                    let slot = match r % 4 {
                        1 => Slot::Local(i),
                        2 => Slot::Global(i),
                        _ => Slot::Stack(i),
                    };
                    let Some(bytes) = sh.debug_value(id, depth, slot) else {
                        break;
                    };
                    let value = bytes.iter().rev().map(|v| format!("{v:02x}")).collect::<String>();
                    vars.push(json!({"name":format!("local {i}"),"value":format!("0x{value}"),"variablesReference":0,"memoryReference":format!("{}:0x{value}",id+1)}));
                }
                return Ok(json!({"variables":vars}));
            }
            "readMemory" | "writeMemory" => {
                ensure!(self.stopped, "pause before inspecting memory");
                let (cpu, addr) = reference(
                    a["memoryReference"].as_str().context("address")?,
                    id,
                    a["offset"].as_i64().unwrap_or_default(),
                )?;
                ensure!(sh.debug_cpus().contains(&cpu), "no such thread");
                let m = sh.memory(cpu).context("no such memory")?;
                if cmd == "readMemory" {
                    let count = a["count"].as_u64().context("byte count")?;
                    ensure!(count <= 1 << 20, "read limit is 1 MiB");
                    let n = count.min((m.len() as u64).saturating_sub(addr));
                    let mut b = vec![0; n as usize];
                    if n > 0 {
                        m.read(addr, &mut b)?;
                    }
                    return Ok(
                        json!({"address":format!("0x{addr:x}"),"data":BASE64.encode(&b),"unreadableBytes":count-n}),
                    );
                }
                let b = BASE64.decode(a["data"].as_str().context("data")?)?;
                ensure!(b.len() <= 1 << 20, "write limit is 1 MiB");
                m.write(addr, &b)?;
                return Ok(json!({"bytesWritten":b.len()}));
            }
            "setBreakpoints" | "setInstructionBreakpoints" => {
                let path = a["source"]["path"].as_str().unwrap_or_default();
                for pc in self.breaks.remove(path).unwrap_or_default() {
                    sh.debug_breakpoint(pc, false);
                }
                let mut reply = vec![];
                let mut set = vec![];
                for b in list() {
                    let pc = if cmd == "setBreakpoints" {
                        self.source_pc(path, b["line"].as_u64().unwrap_or(1))
                    } else {
                        b["instructionReference"]
                            .as_str()
                            .and_then(|s| address(s).ok())
                            .and_then(|n| n.checked_add_signed(b["offset"].as_i64().unwrap_or_default()))
                            .and_then(|n| u32::try_from(n).ok())
                            .map(|n| (n, 0))
                    };
                    if let Some((pc, line)) = pc
                        && sh.debug_breakpoint(pc, true)
                    {
                        set.push(pc);
                        reply.push(json!({"verified":true,"line":line,"instructionReference":format!("0x{pc:x}")}));
                    } else {
                        reply.push(
                            json!({"verified":false,"message":"No instruction found. Check the matching .debug.wasm."}),
                        );
                    }
                }
                self.breaks.insert(path.into(), set);
                for &pc in self.breaks.values().flatten() {
                    sh.debug_breakpoint(pc, true);
                }
                return Ok(json!({"breakpoints":reply}));
            }
            "dataBreakpointInfo" => {
                let name = a["name"].as_str().unwrap_or_default();
                let addr = address(name).ok();
                return Ok(
                    json!({"description":name,"dataId":addr.map(|a|format!("0x{a:x}")),"accessTypes":["read","write","readWrite"]}),
                );
            }
            "setDataBreakpoints" => {
                for (a, n, k) in self.watches.drain(..) {
                    sh.debug_watch(a, n, k, false);
                }
                let mut reply = vec![];
                for b in list() {
                    let mode = match b["accessType"].as_str() {
                        Some("read") => Watch::Read,
                        Some("write") => Watch::Write,
                        _ => Watch::Access,
                    };
                    let n = b["bytes"].as_u64().unwrap_or(1);
                    let ok = b["dataId"].as_str().and_then(|v| address(v).ok()).is_some_and(|p| {
                        if !sh.debug_watch(p, n, mode, true) {
                            return false;
                        }
                        self.watches.push((p, n, mode));
                        true
                    });
                    reply.push(json!({"verified":ok}));
                }
                return Ok(json!({"breakpoints":reply}));
            }
            "pause" => {
                sh.debug_stop();
            }
            "stepIn" | "next" | "stepOut" | "continue" => {
                ensure!(self.stopped, "already running");
                let step = cmd != "continue";
                if step {
                    let pcs = sh.debug_frames(id);
                    ensure!(!pcs.is_empty(), "thread has no stopped frames");
                    if cmd != "stepIn" && a["granularity"] != "instruction" {
                        let line = self.location(pcs[0]).map_or(0, |f| f.line);
                        self.step = Some((id, pcs.len(), line, cmd == "stepOut"));
                    }
                }
                self.stopped = false;
                sh.debug_go(|cpu| {
                    if step {
                        (cpu == id).then_some(Go::Step)
                    } else {
                        Some(Go::On)
                    }
                });
                return Ok(json!({"allThreadsContinued":!step}));
            }
            "exceptionInfo" => {
                return Ok(
                    json!({"exceptionId":"Wasm trap","breakMode":"always","description":format!("{:?}",sh.debug_why(id))}),
                );
            }
            "disconnect" | "terminate" => {
                if cmd == "terminate" || a["terminateDebuggee"] == true {
                    sh.debug_kill();
                }
            }
            "setExceptionBreakpoints" => (),
            _ => bail!("unsupported DAP request {cmd}"),
        }
        Ok(json!({}))
    }
}
pub(super) fn session(sh: &Arc<Shared>, mut stream: Stream) -> Result<()> {
    stream.set_nonblocking(true)?;
    let symbols = Symbols::of(&sh.debug_module().context("no module")?).ok();
    let mut dap = Adapter {
        sh,
        stream,
        seq: 0,
        symbols,
        breaks: Default::default(),
        attached: false,
        configured: false,
        entry: true,
        stopped: false,
        focus: 0,
        step: None,
        watches: vec![],
    };
    let mut bytes = Vec::new();
    loop {
        dap.poll()?;
        let mut buf = [0; 16384];
        match dap.stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => bytes.extend_from_slice(&buf[..n]),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(1));
                continue;
            }
            Err(e) => return Err(e.into()),
        }
        while let Some(req) = packet(&mut bytes)? {
            ensure!(req["type"] == "request", "expected request");
            let cmd = req["command"].as_str().context("command")?;
            let result = dap.request(cmd, &req["arguments"]);
            let mut msg = json!({"type":"response","request_seq":req["seq"],"command":cmd,"success":result.is_ok()});
            match result {
                Ok(body) => msg["body"] = body,
                Err(e) => msg["message"] = e.to_string().into(),
            }
            dap.send(msg)?;
            if cmd == "initialize" {
                dap.event("initialized", json!({}))?;
            }
            if matches!(cmd, "disconnect" | "terminate") {
                return Ok(());
            }
        }
    }
    Ok(())
}
#[test]
fn wide_addresses() {
    assert_eq!(reference("3:0x100000010", 0, -8).unwrap(), (2, 0x100000008));
    assert!(reference("0x0", 0, -1).is_err());
    assert!(reference("0xffffffffffffffff", 0, 1).is_err());
}
