//! Cartridge-local ES modules, isolated Workers and structured messages.
use super::*;
mod buffers;
use buffers::SharedStore;

#[derive(Default)]
struct PortState {
    messages: [VecDeque<Packet>; 2],
    done: bool,
    handle: Weak<v8::IsolateHandle>,
    error: Option<String>,
}
#[derive(Default)]
struct Worker {
    state: Mutex<PortState>,
    stop: AtomicBool,
}
impl Worker {
    fn terminate(&self) {
        self.stop.store(true, Release);
        if let Some(handle) = self.state.lock().unwrap().handle.upgrade() {
            handle.terminate_execution();
        }
    }
}
pub(in crate::engine) struct Child {
    port: Arc<Worker>,
    pub(super) entry: String,
    dsp: bool,
    _charge: Charge,
}
struct Ports {
    sh: Arc<Shared>,
    rank: usize,
    child: Option<Child>,
    workers: RefCell<HashMap<u32, Arc<Worker>>>,
    next: std::cell::Cell<u32>,
    heap: RefCell<Charge>,
}
impl Drop for Ports {
    fn drop(&mut self) {
        for w in self.workers.get_mut().values() {
            w.terminate();
        }
    }
}
pub(super) struct Charge {
    room: Option<Arc<crate::budget::Budget>>,
    pages: u64,
}
impl Charge {
    pub fn new(sh: &Shared, bytes: usize) -> Result<Self> {
        let mut c = Self {
            room: Some(sh.budget.clone()),
            pages: 0,
        };
        c.resize(bytes)?;
        Ok(c)
    }
    fn resize(&mut self, bytes: usize) -> Result<()> {
        let pages = (bytes as u64).div_ceil(65536);
        if let Some(room) = &self.room {
            if pages > self.pages {
                ensure!(room.take(pages - self.pages), "cartridge RAM exhausted")
            } else {
                room.give(self.pages - pages)
            }
        }
        self.pages = pages;
        Ok(())
    }
    pub fn heap(&mut self, scope: &mut PinScope) -> Result<()> {
        buffers::sweep(scope);
        let stats = scope.get_heap_statistics();
        self.resize(
            stats
                .total_heap_size()
                .saturating_add(stats.external_memory()),
        )
    }
}
impl Drop for Charge {
    fn drop(&mut self) {
        if let Some(r) = &self.room {
            r.give(self.pages)
        }
    }
}

#[derive(Default)]
struct Serializer(std::rc::Rc<RefCell<Vec<SharedStore>>>);
impl v8::ValueSerializerImpl for Serializer {
    fn throw_data_clone_error<'s>(&self, scope: &mut PinScope<'s, '_>, msg: Local<'s, v8::String>) {
        let e = v8::Exception::type_error(scope, msg);
        scope.throw_exception(e);
    }
    fn get_shared_array_buffer_id<'s>(
        &self,
        scope: &mut PinScope<'s, '_>,
        b: Local<'s, v8::SharedArrayBuffer>,
    ) -> Option<u32> {
        let mut stores = self.0.borrow_mut();
        let id = stores.len() as u32;
        stores.push(SharedStore::retain(scope, b.get_backing_store()));
        Some(id)
    }
}
struct Deserializer(Vec<SharedStore>);
impl v8::ValueDeserializerImpl for Deserializer {
    fn get_shared_array_buffer_from_id<'s>(
        &self,
        scope: &mut PinScope<'s, '_>,
        id: u32,
    ) -> Option<Local<'s, v8::SharedArrayBuffer>> {
        Some(self.0.get(id as usize)?.receive(scope))
    }
}
struct Packet {
    data: Vec<u8>,
    shared: Vec<SharedStore>,
    moved: Vec<Store>,
    _charge: Charge,
}
impl Packet {
    fn decode<'s>(self, scope: &mut PinScope<'s, '_>) -> Result<Local<'s, v8::Value>> {
        let d = v8::ValueDeserializer::new(scope, Box::new(Deserializer(self.shared)), &self.data);
        for (i, b) in self.moved.iter().enumerate() {
            d.transfer_array_buffer(i as u32, v8::ArrayBuffer::with_backing_store(scope, b));
        }
        let ctx = scope.get_current_context();
        ensure!(d.read_header(ctx) == Some(true), "message header");
        d.read_value(ctx).context("messageerror")
    }
}
fn post<'s>(
    scope: &mut PinScope<'s, '_>,
    sh: &Shared,
    w: &Worker,
    side: usize,
    value: Local<'s, v8::Value>,
    list: Local<'s, v8::Value>,
) -> Result<()> {
    let list = Local::<v8::Array>::try_from(list)?;
    ensure!(list.length() <= 4096, "transfer list too long");
    let mut buffers = Vec::new();
    let delegate = Serializer::default();
    let stores = delegate.0.clone();
    let s = v8::ValueSerializer::new(scope, Box::new(delegate));
    for i in 0..list.length() {
        let item = list.get_index(scope, i).context("transfer entry")?;
        let b = Local::<v8::ArrayBuffer>::try_from(item)?;
        ensure!(
            b.is_detachable() && !b.was_detached() && !buffers.contains(&b),
            "invalid transfer list"
        );
        s.transfer_array_buffer(i, b);
        buffers.push(b);
    }
    s.write_header();
    ensure!(
        s.write_value(scope.get_current_context(), value) == Some(true),
        "DataCloneError"
    );
    let data = s.release();
    ensure!(
        !buffers.iter().any(|b| b.was_detached()),
        "detached during clone"
    );
    let moved: Vec<_> = buffers.iter().map(|b| b.get_backing_store()).collect();
    let size = data.len() + moved.iter().map(|b| b.byte_length()).sum::<usize>();
    ensure!(size <= 256 << 20, "worker message too large");
    let packet = Packet {
        data,
        shared: stores.take(),
        moved,
        _charge: Charge::new(sh, size)?,
    };
    // Only lock after all JS getters have run. A failed enqueue must not detach.
    let mut state = w.state.lock().unwrap();
    if state.done || w.stop.load(Acquire) {
        return Ok(());
    }
    ensure!(
        state.messages[side].len() < 256,
        "worker message queue full"
    );
    for b in buffers {
        ensure!(b.detach(None) == Some(true), "cannot detach buffer")
    }
    state.messages[side].push_back(packet);
    drop(state);
    Ok(())
}

pub(super) fn bridge(
    scope: &mut PinScope,
    args: v8::FunctionCallbackArguments,
    mut rv: v8::ReturnValue,
) {
    match dispatch_worker(scope, &args) {
        Ok(Some(v)) => rv.set(v),
        Ok(None) => {}
        Err(e) => {
            if let Some(msg) = v8::String::new(scope, &e.to_string()) {
                let ex = v8::Exception::type_error(scope, msg);
                scope.throw_exception(ex);
            }
        }
    }
}
// Promise handlers can be attached during the same microtask checkpoint.
// Retain the actual promise until then, including async RAF/timer failures.
type Rejections = std::collections::HashSet<v8::Global<v8::Promise>>;

extern "C" fn rejection(msg: v8::PromiseRejectMessage) {
    use v8::PromiseRejectEvent::*;
    v8::callback_scope!(unsafe scope, &msg);
    let promise = v8::Global::new(scope, msg.get_promise());
    let mut pending = scope
        .get_slot::<RefCell<Rejections>>()
        .unwrap()
        .borrow_mut();
    match msg.get_event() {
        PromiseRejectWithNoHandler => {
            pending.insert(promise);
        }
        PromiseHandlerAddedAfterReject => {
            pending.remove(&promise);
        }
        _ => {}
    }
}

struct Modules(HashMap<String, v8::Global<v8::Module>>, v8::Global<v8::Value>);
impl Modules {
    fn name(&self, module: Local<v8::Module>) -> Option<&str> {
        self.0
            .iter()
            .find(|(_, m)| *m == &module)
            .map(|(n, _)| n.as_str())
    }
}
extern "C" fn import_meta(
    ctx: Local<v8::Context>,
    module: Local<v8::Module>,
    meta: Local<v8::Object>,
) {
    v8::callback_scope!(unsafe scope,ctx);
    v8::scope!(let scope,scope);
    if let Some(path) = scope
        .get_slot::<Modules>()
        .and_then(|m| m.name(module))
        .map(str::to_owned)
    {
        if path == "\0zeus-internal:three" {
            let api = scope.get_slot::<Modules>().unwrap().1.clone();
            let api = Local::new(scope, api);
            let _ = property(scope, meta, "three", api);
        }
        let url = if let Some(specifier) = path.strip_prefix('\0') {
            specifier.into()
        } else {
            format!("cart:///{path}")
        };
        if let Some(s) = v8::String::new(scope, &url) {
            let _ = property(scope, meta, "url", s.into());
        }
    }
}
pub(super) fn resolve<'s>(
    ctx: Local<'s, v8::Context>,
    spec: Local<'s, v8::String>,
    _: Local<'s, v8::FixedArray>,
    from: Local<'s, v8::Module>,
) -> Option<Local<'s, v8::Module>> {
    v8::callback_scope!(unsafe scope,ctx);
    let path = spec.to_rust_string_lossy(scope);
    // Only these player-owned libraries bypass the cartridge path resolver.
    // Cartridge names and built-ins never share cache keys. Only these
    // three wrappers can reach the module with the native adapter.
    let internal = matches!(
        scope.get_slot::<Modules>()?.name(from)?,
        "\0three" | "\0three/webgpu" | "\0three/addons/loaders/GLTFLoader.js"
    );
    let builtin = match path.as_str() {
        "three" => Some(include_str!("js/three-core.js")),
        "three/webgpu" => Some("export * from 'three'; export {WebGPURenderer} from 'zeus-internal:three';"),
        "three/addons/loaders/GLTFLoader.js" => Some("export {GLTFLoader} from 'zeus-internal:three';"),
        "zeus-internal:three" if internal => Some(include_str!("js/three-bundle.js")),
        "zeus:rapier" => Some(include_str!("js/rapier.js")),
        "zeus:rapier2d" => Some(include_str!("js/rapier2d.js")),
        "zeus:rapier3d" => Some(include_str!("js/rapier3d.js")),
        "zeus:pixi" => Some(include_str!("js/pixi.js")),
        "zeus:av1" => Some(include_str!("js/av1.js")),
        _ => None,
    };
    if let Some(source) = builtin {
        let path = format!("\0{path}");
        if let Some(m) = scope.get_slot::<Modules>()?.0.get(&path).cloned() {
            return Some(Local::new(scope, m));
        }
        let code = v8::String::new(scope, source)?;
        let origin = v8::ScriptOrigin::new(
            scope,
            spec.into(),
            0,
            0,
            false,
            0,
            None,
            false,
            false,
            true,
            None,
        );
        let mut source = v8::script_compiler::Source::new(code, Some(&origin));
        let module = v8::script_compiler::compile_module(scope, &mut source)?;
        let saved = v8::Global::new(scope, module);
        scope.get_slot_mut::<Modules>()?.0.insert(path, saved);
        return Some(module);
    }
    let modules = scope.get_slot::<Modules>()?;
    let base = modules
        .name(from)?
        .rsplit_once('/')
        .map_or("", |(dir, _)| dir);
    let name = if let Some(p) = path.strip_prefix("./") {
        if base.is_empty() {
            p.to_owned()
        } else {
            format!("{base}/{p}")
        }
    } else {
        path.strip_prefix("cart:///").unwrap_or("").to_owned()
    };
    let allowed = &scope.get_slot::<Rc<Ports>>()?.sh.game.manifest.modules;
    if zeus_cart::valid_path(&name) && allowed.contains(&name) {
        let m = modules.0.get(&name)?.clone();
        return Some(Local::new(scope, m));
    }
    let msg = v8::String::new(scope, &format!("undeclared cartridge module {path}"))?;
    let err = v8::Exception::type_error(scope, msg);
    scope.throw_exception(err);
    None
}
pub(super) unsafe extern "C" fn deny_compile(_: Local<v8::Context>, _: Local<v8::String>) -> bool {
    false
}
pub(super) fn configure(
    isolate: &mut v8::OwnedIsolate,
    sh: &Arc<Shared>,
    rank: usize,
    child: Option<Child>,
    handle: &Arc<v8::IsolateHandle>,
) -> Result<()> {
    isolate.set_allow_wasm_code_generation_callback(deny_compile);
    isolate.set_host_initialize_import_meta_object_callback(import_meta);
    isolate.set_slot(RefCell::new(Rejections::default()));
    isolate.set_promise_reject_callback(rejection);
    if let Some(c) = &child {
        c.port.state.lock().unwrap().handle = Arc::downgrade(handle);
    }
    isolate.set_slot(Rc::new(Ports {
        sh: sh.clone(),
        rank,
        child,
        workers: Default::default(),
        next: std::cell::Cell::new(1),
        heap: RefCell::new(Charge::new(sh, 0)?),
    }));
    Ok(())
}
pub(super) fn checkpoint(scope: &mut PinScope) -> Result<()> {
    // Timers used by Atomics.waitAsync and V8 foreground work need turns
    // even while the game has no JavaScript timer or animation callback.
    let platform = v8::V8::get_current_platform();
    for _ in 0..16 {
        if !v8::Platform::pump_message_loop(&platform, scope, false) {
            break;
        }
    }
    scope.perform_microtask_checkpoint();
    let ports = scope.get_slot::<Rc<Ports>>().unwrap().clone();
    ports.heap.borrow_mut().heap(scope)?;
    let error = scope
        .get_slot::<RefCell<Rejections>>()
        .unwrap()
        .borrow_mut()
        .drain()
        .next();
    if let Some(p) = error {
        let reason = Local::new(scope, p).result(scope);
        bail!(
            "unhandled rejection: {}",
            reason.to_rust_string_lossy(scope)
        )
    }
    Ok(())
}
pub(super) fn scratch<'s>(
    scope: &mut PinScope<'s, '_>,
    state: &State,
) -> Result<Local<'s, v8::Value>> {
    // Child owns the initial reservation, Host owns subsequent growth.
    let ty = state.borrow().cpu.game.memory;
    let (mem, backing) = allocate(scope, ty)?;
    state.borrow_mut().memory = backing;
    mem.object(scope).context("worker scratch allocation")
}

fn spawn(ports: &Ports, entry: String, node: u64) -> Result<u32> {
    let sh = &ports.sh;
    let dsp = node != 0;
    let manifest = &sh.game.manifest;
    ensure!(
        ports.child.as_ref().is_none_or(|c| !c.dsp)
            && (dsp || ports.child.is_none() && !manifest.turbo),
        "cannot spawn a nested or Turbo Worker"
    );
    ensure!(
        if dsp {
            manifest.audio_worklets.contains(&entry)
        } else {
            manifest.workers.contains(&entry)
        },
        "undeclared script {entry}"
    );
    let id = ports.next.get();
    ports
        .next
        .set(id.checked_add(1).context("too many Workers")?);
    let worker = Arc::new(Worker::default());
    let child = Child {
        entry,
        port: worker.clone(),
        dsp,
        _charge: Charge::new(sh, 16 << 20)?,
    };
    ensure!(
        sh.live
            .try_update(AcqRel, Acquire, |n| (n < 64).then_some(n + 1))
            .is_ok(),
        "too many live threads"
    );
    let cpu = Cpu {
        helper: true,
        worklet: node,
        physics_owner: sh.physics.worker_owner()?,
        ..Cpu::new(sh, ports.rank)
    };
    let shared = sh.clone();
    let port = worker.clone();
    let result = std::thread::Builder::new()
        .name(format!("JS {id}"))
        .stack_size(4 << 20)
        .spawn(move || {
            let _end = Ended(&shared);
            let work = (|| -> Result<()> {
                let mut worker = Instance::create(cpu, Some(child))?;
                while !port.stop.load(Acquire) && !shared.done.load(Acquire) {
                    if worker.call(
                        "__web_frame",
                        &[Arg::F64(shared.start.elapsed().as_secs_f64() * 1000.)],
                    )? != 0
                    {
                        break;
                    }
                    if !dsp {
                        std::thread::sleep(std::time::Duration::from_millis(1));
                    }
                }
                Ok(())
            })();
            let mut state = port.state.lock().unwrap();
            state.done = true;
            if !port.stop.load(Acquire) {
                state.error = work.err().map(|e| format!("{e:#}"));
            }
        });
    if let Err(e) = result {
        sh.live.fetch_sub(1, AcqRel);
        return Err(e.into());
    }
    ports.workers.borrow_mut().insert(id, worker);
    Ok(id)
}
fn dispatch_worker<'s>(
    scope: &mut PinScope<'s, '_>,
    args: &v8::FunctionCallbackArguments,
) -> Result<Option<Local<'s, v8::Value>>> {
    let ports = scope.get_slot::<Rc<Ports>>().unwrap().clone();
    let op = args.get(0).to_rust_string_lossy(scope);
    match op.as_str() {
        "spawn" => {
            let path = args.get(1).to_rust_string_lossy(scope);
            let node = args.get(2).uint32_value(scope).context("bad worklet")?;
            let id = spawn(&ports, path, node as u64)?;
            return Ok(Some(v8::Integer::new_from_unsigned(scope, id).into()));
        }
        "wasm" => {
            let name = args.get(1).to_rust_string_lossy(scope);
            ensure!(
                ports.sh.game.manifest.wasm_helpers.contains(&name),
                "undeclared Wasm helper"
            );
            let bytes = ports.sh.game.file(&name)?;
            zeus_cart::helper(&bytes)?;
            let module =
                v8::WasmModuleObject::compile(scope, &bytes).context("invalid Wasm helper")?;
            return Ok(Some(module.into()));
        }
        _ => {}
    }
    let id = args.get(1).uint32_value(scope).context("bad Worker")?;
    let (worker, side) = if id == 0 {
        (
            ports.child.as_ref().context("not a Worker")?.port.clone(),
            1,
        )
    } else {
        (
            ports
                .workers
                .borrow()
                .get(&id)
                .context("unknown Worker")?
                .clone(),
            0,
        )
    };
    match op.as_str() {
        "post" => {
            let data = Local::new(scope, args.get(2));
            let list = Local::new(scope, args.get(3));
            post(scope, &ports.sh, &worker, side, data, list)?;
        }
        "poll" => {
            let msg = worker.state.lock().unwrap().messages[1 - side].pop_front();
            if let Some(msg) = msg {
                return Ok(Some(msg.decode(scope)?));
            }
        }
        "error" => {
            let error = worker.state.lock().unwrap().error.take();
            if let Some(e) = error {
                return Ok(Some(
                    v8::String::new(scope, &e).context("worker error")?.into(),
                ));
            }
        }
        "stop" => {
            worker.terminate();
            ports.workers.borrow_mut().remove(&id);
        }
        _ => bail!("bad worker operation"),
    }
    Ok(None)
}

pub(super) fn init<'s>(
    scope: &mut PinScope<'s, '_>,
    imports: Local<'s, v8::Object>,
    policy: Local<'s, v8::Function>,
    sh: &Arc<Shared>,
) -> Result<Option<Local<'s, v8::Value>>> {
    buffers::install(scope, sh)?;
    let ports = scope.get_slot::<Rc<Ports>>().unwrap().clone();
    let manifest = &sh.game.manifest;
    let path = ports.child.as_ref().map_or(&manifest.entry, |c| &c.entry);
    let role = if ports.child.as_ref().is_some_and(|c| c.dsp) {
        "dsp"
    } else if ports.child.is_some() {
        "worker"
    } else if manifest.turbo {
        "turbo"
    } else {
        "main"
    };
    let source = concat!(
        include_str!("js/start.js"),
        include_str!("js/services.js"),
        include_str!("js/physics-abi.js"),
        include_str!("js/physics.js"),
        include_str!("js/gpu.js"),
        include_str!("js/sprite.js"),
        include_str!("js/mpi.js"),
        include_str!("js/audio.js"),
        include_str!("js/video.js"),
        include_str!("js/three-bridge.js"),
        include_str!("js/end.js")
    );
    let Some(boot) = script(scope, source) else {
        return Ok(None);
    };
    let boot = Local::<v8::Function>::try_from(boot)?;
    let port = v8::Function::new(scope, bridge).context("worker bridge")?;
    let role = v8::String::new(scope, role).unwrap();
    let abi = v8::String::new(scope, include_str!("js/gpu.json")).unwrap();
    let abi = v8::json::parse(scope, abi).context("invalid GPU metadata")?;
    let recv = v8::undefined(scope);
    let exports = boot.call(
        scope,
        recv.into(),
        &[imports.into(), policy.into(), port.into(), role.into(), abi],
    );
    if exports.is_none() {
        return Ok(None);
    }
    let mut modules = HashMap::new();
    for name in std::iter::once(path).chain(&manifest.modules) {
        let bytes = sh.game.file(name)?;
        let code = v8::String::new_from_utf8(scope, &bytes, v8::NewStringType::Normal)
            .context("script too large")?;
        let url = v8::String::new(scope, &format!("cart:///{name}")).unwrap();
        let origin = v8::ScriptOrigin::new(
            scope,
            url.into(),
            0,
            0,
            false,
            -1,
            None,
            false,
            false,
            true,
            None,
        );
        let mut src = v8::script_compiler::Source::new(code, Some(&origin));
        let Some(m) = v8::script_compiler::compile_module(scope, &mut src) else {
            return Ok(None);
        };
        modules.insert(name.clone(), v8::Global::new(scope, m));
    }
    let module = Local::new(scope, &modules[path]);
    let api_key = v8::String::new(scope, "__three").unwrap();
    let api = Local::<v8::Object>::try_from(exports.unwrap())?
        .get(scope, api_key.into())
        .context("missing 3D bridge")?;
    let api = v8::Global::new(scope, api);
    scope.set_slot(Modules(modules, api));
    if let Some(agent) = scope
        .get_slot::<std::rc::Weak<crate::dev::inspect::Agent>>()
        .and_then(|a| a.upgrade())
    {
        agent.start();
    }
    if module.instantiate_module(scope, resolve) != Some(true) || module.evaluate(scope).is_none() {
        return Ok(None);
    }
    checkpoint(scope)?;
    Ok(exports)
}

#[test]
fn rank_heap_grows_on_demand_against_the_shared_budget() -> Result<()> {
    assert_eq!(instance_heap_limit(Kind::Js, true), 256 << 20);
    for kind in [Kind::Wasm32, Kind::Wasm64] {
        assert_eq!(instance_heap_limit(kind, false), 256 << 20);
    }

    let mut rank = isolate(false, instance_heap_limit(Kind::Js, false));
    v8::scope!(let scope, &mut rank);
    let context = v8::Context::new(scope, Default::default());
    let scope = &mut v8::ContextScope::new(scope, context);
    assert_eq!(scope.get_heap_statistics().heap_size_limit(), 1 << 30);

    // Start with 64 MiB, then let another consumer take the remaining
    // pages before the rank needs more space.
    let budget = Budget::new(1024);
    let mut charge = Charge {
        room: Some(budget.clone()),
        pages: 0,
    };
    charge.heap(scope)?;
    let spare = budget.left();
    assert!((1..1024).contains(&spare));
    assert!(budget.take(spare));
    script(scope, "globalThis.live = new Array(1 << 20).fill(7)").unwrap();
    assert_eq!(
        charge.heap(scope).unwrap_err().to_string(),
        "cartridge RAM exhausted"
    );
    budget.give(spare);
    charge.heap(scope)?;
    assert!(budget.left() < spare);
    drop(charge);
    assert_eq!(budget.left(), 1024);
    Ok(())
}
