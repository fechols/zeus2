//! Only compiled modules and backing stores cross threads. Handles and
//! callback state live in the isolate that created them.
use super::*;
use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    sync::{Once, Weak},
};
use v8::{Local, PinScope, ValueDeserializerHelper, ValueSerializerHelper};
use wasmparser::{FuncType, ValType, Validator};
use zeus_cart::Kind;
mod instrument;
mod js;
mod contact;
pub(crate) use contact::run as contact_worklet;

// PartitionAlloc checks JIT entitlements even when the runtime is linked
// without the player, for example in the standalone runtime tests.
#[cfg(target_os = "macos")]
#[link(name = "CoreFoundation", kind = "framework")]
#[link(name = "Security", kind = "framework")]
unsafe extern "C" {}

#[cfg(windows)]
fn prepare_v8_flags() {
    use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};
    // UPX restores the PE image in executable pages. V8 requires the first
    // flag page to be writable data before it seals the entire FlagValues
    // region read-only. This symbol is page-aligned in the pinned MSVC build.
    unsafe extern "C" {
        #[link_name = "?v8_flags@internal@v8@@3UFlagValues@12@A"]
        static mut FLAGS: u8;
    }
    let page = std::ptr::addr_of_mut!(FLAGS);
    assert_eq!(page.addr() % 4096, 0);
    let mut old = 0;
    // SAFETY: the linked object owns at least one whole page, and this
    // executes once before any V8 threads start. Remove execute permission.
    assert_ne!(
        unsafe { VirtualProtect(page.cast(), 4096, PAGE_READWRITE, &mut old) },
        0
    );
}

const DEFAULT_HEAP_LIMIT: usize = 256 << 20;

fn instance_heap_limit(kind: Kind, helper: bool) -> usize {
    // Only the JavaScript entry and Turbo ranks get the larger object heap.
    // Workers, AudioWorklets and Wasm instances keep their existing limit.
    if kind == Kind::Js && !helper {
        1 << 30
    } else {
        DEFAULT_HEAP_LIMIT
    }
}

fn isolate(wait: bool, max_heap: usize) -> v8::OwnedIsolate {
    static PLATFORM: Once = Once::new();
    PLATFORM.call_once(|| {
        #[cfg(windows)]
        prepare_v8_flags();
        // A partial reservation weakens the sandbox. Fail closed on hosts
        // whose address space cannot accommodate it.
        v8::V8::set_flags_from_string("--sandbox-prohibit-insecure-mode");
        v8::V8::initialize_platform(v8::new_default_platform(0, false).make_shared());
        v8::V8::initialize();
        // The same runtime check as rusty_v8's own sandbox test. The crate
        // currently exposes this only through the C ABI of binding.cc.
        unsafe extern "C" {
            fn v8__V8__IsSandboxEnabled() -> bool;
        }
        // SAFETY: a no-argument query on the initialized platform.
        assert!(
            unsafe { v8__V8__IsSandboxEnabled() },
            "Zeus requires a sandboxed V8 build"
        );
    });
    v8::Isolate::new(
        v8::Isolate::create_params()
            .allow_atomics_wait(wait)
            // Zero lets V8 start small. JS checkpoints charge the shared
            // cartridge budget for the heap as it grows.
            .heap_limits(0, max_heap),
    )
}

struct HeapLimit {
    handle: Arc<v8::IsolateHandle>,
    reached: std::sync::atomic::AtomicBool,
}

extern "C" fn heap_limit(data: *mut std::ffi::c_void, current: usize, _: usize) -> usize {
    // SAFETY: run registers the address of its immutable local before
    // entering guest code. It remains alive until the isolate is dropped.
    let limit = unsafe { &*data.cast::<HeapLimit>() };
    limit
        .reached
        .store(true, std::sync::atomic::Ordering::Relaxed);
    limit.handle.terminate_execution();
    // Leave V8 room to unwind the interrupted execution.
    current.saturating_add(32 << 20)
}

#[derive(Default)]
pub(super) struct Cancellation {
    isolates: Mutex<Vec<Weak<v8::IsolateHandle>>>,
}

impl Cancellation {
    pub fn cancel(&self) {
        for handle in self
            .isolates
            .lock()
            .unwrap()
            .iter()
            .filter_map(Weak::upgrade)
        {
            handle.terminate_execution();
        }
    }
    fn register(&self, isolate: &v8::OwnedIsolate) -> Arc<v8::IsolateHandle> {
        let handle = Arc::new(isolate.thread_safe_handle());
        let mut active = self.isolates.lock().unwrap();
        active.retain(|h| h.strong_count() != 0);
        active.push(Arc::downgrade(&handle));
        handle
    }
}

fn script<'s>(scope: &mut PinScope<'s, '_>, source: &str) -> Option<Local<'s, v8::Value>> {
    let code = v8::String::new(scope, source)?;
    v8::Script::compile(scope, code, None)?.run(scope)
}

type Store = v8::SharedRef<v8::BackingStore>;
struct Writer;
impl v8::ValueSerializerImpl for Writer {
    fn throw_data_clone_error<'s>(
        &self,
        scope: &mut PinScope<'s, '_>,
        message: Local<'s, v8::String>,
    ) {
        let e = v8::Exception::error(scope, message);
        scope.throw_exception(e);
    }
    fn get_shared_array_buffer_id<'s>(
        &self,
        _: &mut PinScope<'s, '_>,
        _: Local<'s, v8::SharedArrayBuffer>,
    ) -> Option<u32> {
        Some(0)
    }
}

struct Reader(Store);
impl v8::ValueDeserializerImpl for Reader {
    fn get_shared_array_buffer_from_id<'s>(
        &self,
        scope: &mut PinScope<'s, '_>,
        id: u32,
    ) -> Option<Local<'s, v8::SharedArrayBuffer>> {
        (id == 0).then(|| v8::SharedArrayBuffer::with_backing_store(scope, &self.0))
    }
}

/// Structured clone transfers WebAssembly.Memory the same way a web
/// worker receives one. The metadata here never comes from a cartridge.
struct Memory {
    store: Arc<Mutex<Store>>,
    metadata: Vec<u8>,
}

impl Memory {
    fn object<'s>(&self, scope: &mut PinScope<'s, '_>) -> Option<Local<'s, v8::Value>> {
        let reader = Reader(self.store.lock().unwrap().clone());
        let d = v8::ValueDeserializer::new(scope, Box::new(reader), &self.metadata);
        let context = scope.get_current_context();
        d.read_header(context)?.then_some(())?;
        d.read_value(context)
    }
}

fn property<'s>(
    scope: &mut PinScope<'s, '_>,
    object: Local<'s, v8::Object>,
    name: &str,
    value: Local<'s, v8::Value>,
) -> Result<()> {
    let key = v8::String::new(scope, name).context("property name")?;
    ensure!(
        object.create_data_property(scope, key.into(), value) == Some(true),
        "property {name}"
    );
    Ok(())
}

pub(super) struct Binding {
    ns: String,
    name: String,
    ty: FuncType,
    callback: web::Host,
}
impl Binding {
    fn new(ns: &str, name: &str, ty: FuncType) -> Result<Self> {
        let callback =
            web::import(ns, name).with_context(|| format!("unknown host import {ns}.{name}"))?;
        Ok(Self {
            ns: ns.into(),
            name: name.into(),
            ty,
            callback,
        })
    }
}
pub(super) fn bindings(program: &[u8], wide: bool) -> Result<(Vec<Binding>, u64)> {
    use wasmparser::types::EntityType;
    let validated = Validator::new_with_features(zeus_cart::features()).validate_all(program)?;
    let types = validated.as_ref();
    let mut result = Vec::new();
    for (ns, name, entity) in types.core_imports().unwrap() {
        match entity {
            EntityType::Memory(m) if ns == "env" && name == "memory" && m.memory64 == wide => {}
            EntityType::Func(id) => {
                let ty = types[id].unwrap_func();
                ensure!(
                    zeus_cart::accepts_import(ns, name, ty, wide),
                    "unsupported host ABI for {ns}.{name}"
                );
                result.push(Binding::new(ns, name, ty.clone())?);
            }
            _ => bail!("unsupported import {ns}.{name}"),
        }
    }
    let mut tables = 0u64;
    for i in 0..types.table_count() {
        tables = tables.saturating_add(types.table_at(i).initial);
    }
    ensure!(tables <= MAX_TABLE, "table too large");
    Ok((result, tables))
}
const MAX_TABLE: u64 = 16 << 20;
fn pages(entries: u64) -> u64 {
    (entries * 8).div_ceil(65536)
}
pub(super) struct Module {
    code: Option<v8::CompiledWasmModule>,
    imports: Vec<Binding>,
    tables: u64,
    pub early: bool,
    pub demo: bool,
    stores: Vec<(Memory, SharedMemory)>,
}
impl Module {
    pub fn compile(
        game: &Game,
        bytes: &[u8],
        ranks: usize,
        budget: Arc<Budget>,
        debug: bool,
        locations: Option<&mut crate::dev::profile::Locations>,
    ) -> Result<Self> {
        let ty = game.memory;
        ensure!(
            budget.take(ty.initial * ranks as u64),
            "not enough memory for {ranks} ranks"
        );
        let mut isolate = isolate(false, DEFAULT_HEAP_LIMIT);
        v8::scope!(let scope,&mut isolate);
        let context = v8::Context::new(scope, Default::default());
        let scope = &mut v8::ContextScope::new(scope, context);
        v8::tc_scope!(let scope,scope);
        let (code, imports, tables) = if game.manifest.kind == Kind::Js {
            if let Some(locations) = locations {
                let name = &game.manifest.entry;
                if let Ok(map) = game.file(&format!("{name}.map")) {
                    locations.load_map(name, &map);
                    locations.load_map(&format!("cart:///{name}"), &map);
                }
            }
            let mut imports = Vec::new();
            for &(ns, name) in zeus_cart::IMPORTS {
                if ns != "wasi" {
                    imports.push(Binding::new(
                        ns,
                        name,
                        zeus_cart::signature(ns, name, false).unwrap(),
                    )?);
                }
            }
            (None, imports, 0)
        } else {
            let (imports, tables) = bindings(bytes, ty.wide)?;
            let prepared = instrument::prepare(bytes, ty, imports.len().try_into()?, debug, locations)?;
            let Some(module) = v8::WasmModuleObject::compile(scope, &prepared) else {
                let msg = scope
                    .exception()
                    .map(|x| x.to_rust_string_lossy(scope))
                    .unwrap_or_default();
                bail!("V8 WebAssembly compilation: {msg}");
            };
            (Some(module.get_compiled_module()), imports, tables)
        };
        let early = code.is_some()
            && imports
                .iter()
                .any(|b| b.ns == "web" && b.name == "input_tick");
        let stores = (0..ranks)
            .map(|_| allocate(scope, ty))
            .collect::<Result<_>>()?;
        let demo = imports
            .iter()
            .any(|b| b.ns == "zeus" && b.name == "attract");
        Ok(Self {
            code,
            imports,
            tables,
            early,
            stores,
            demo,
        })
    }
    pub fn memories(&self) -> Vec<SharedMemory> {
        self.stores.iter().map(|s| s.1.clone()).collect()
    }
}

fn allocate(scope: &mut PinScope, ty: zeus_cart::Memory) -> Result<(Memory, SharedMemory)> {
    let context = scope.get_current_context();
    let max = ty.maximum;
    let (addr, n) = if ty.wide { ("i64", "n") } else { ("i32", "") };
    let code = format!(
        "new WebAssembly.Memory({{address:'{addr}',initial:{}{n},maximum:{max}{n},shared:true}})",
        ty.initial
    );
    let memory = script(scope, &code).context("cannot reserve shared Wasm memory")?;
    let key = v8::String::new(scope, "buffer").unwrap();
    let value = memory
        .to_object(scope)
        .and_then(|m| m.get(scope, key.into()))
        .context("missing memory buffer")?;
    let buffer = Local::<v8::SharedArrayBuffer>::try_from(value)?;
    let store = Arc::new(Mutex::new(buffer.get_backing_store()));
    let s = v8::ValueSerializer::new(scope, Box::new(Writer));
    s.write_header();
    ensure!(
        s.write_value(context, memory) == Some(true),
        "cannot transfer Wasm memory"
    );
    let memory = Memory {
        store: store.clone(),
        metadata: s.release(),
    };
    let ptr = store
        .lock()
        .unwrap()
        .data()
        .context("no backing store")?
        .as_ptr()
        .cast();
    // SAFETY: shared Wasm stores have stable addresses. Retain the store
    // through the final host operation and check the live committed size.
    let backing = unsafe {
        SharedMemory::external(ptr, max as usize * 65536, move || {
            store.lock().unwrap().byte_length()
        })
    };
    Ok((memory, backing.with_width(ty.wide)))
}

struct Host {
    cpu: Cpu,
    memory: SharedMemory,
    error: Option<anyhow::Error>,
    entries: u64,
    reserved: u64,
    scratch_pages: u64,
}
impl Drop for Host {
    fn drop(&mut self) {
        crate::debug::end(&self.cpu.shared, self.cpu.id);
        if self.cpu.game.manifest.kind == Kind::Js || !self.cpu.helper {
            self.cpu.physics.close_owner(self.cpu.physics_owner);
        }
        self.cpu
            .budget
            .give(pages(self.reserved) + self.scratch_pages);
    }
}
type State = Rc<RefCell<Host>>;
fn dispatch(scope: &mut PinScope, args: v8::FunctionCallbackArguments, mut rv: v8::ReturnValue) {
    let state = scope.get_slot::<State>().unwrap().clone();
    let mut state = state.borrow_mut();
    let Host {
        cpu, memory, error, ..
    } = &mut *state;
    let sh = cpu.shared.clone();
    let id = args.data().uint32_value(scope).unwrap() as usize;
    let b = &sh.program.get().unwrap().imports[id];
    let result = (|| -> Result<u64> {
        if cpu.helper && cpu.worklet == physics::HOOK {
            ensure!(
                b.ns == "zeus" && b.name == "physics_wait",
                "device access in physics worklet"
            );
        }
        let mut words = [0u64; 12];
        ensure!(
            args.length() as usize == b.ty.params().len(),
            "wrong argument count: {}",
            b.name
        );
        for (i, ty) in b.ty.params().iter().enumerate() {
            let x = args.get(i as i32);
            words[i] = match ty {
                ValType::I32 if x.is_number() => x.uint32_value(scope).unwrap() as u64,
                ValType::I64 if x.is_big_int() => Local::<v8::BigInt>::try_from(x)?.u64_value().0,
                ValType::F64 if x.is_number() => x.number_value(scope).unwrap().to_bits(),
                _ => bail!("invalid argument {i} for {}", b.name),
            };
        }
        let _waiting=if sh.debug.is_some() && matches!(b.name.as_str(),"input_tick"|"physics_wait"|"turbo"|"wait"|"audio"|"demux"){
            crate::debug::waiting(&sh,cpu.id)
        }else{None};
        (b.callback)(
            &mut Call { data: cpu, memory },
            &words[..b.ty.params().len()],
        )
    })();
    match result {
        Ok(v) => match b.ty.results().first() {
            Some(ValType::I32) => rv.set_int32(v as i32),
            Some(ValType::I64) => rv.set(v8::BigInt::new_from_i64(scope, v as i64).into()),
            Some(ValType::F64) => rv.set_double(f64::from_bits(v)),
            _ => {}
        },
        Err(e) => {
            *error = Some(e);
            let msg = v8::String::new(scope, "host call failed").unwrap();
            scope.throw_exception(msg.into());
        }
    }
}

// Only trusted bootstrap code has access to the private growth and wait imports.
fn policy(scope: &mut PinScope, args: v8::FunctionCallbackArguments, mut rv: v8::ReturnValue) {
    let state = scope.get_slot::<State>().unwrap().clone();
    let mut h = state.borrow_mut();
    let n = |i| {
        let x = args.get(i);
        if let Ok(v) = Local::<v8::BigInt>::try_from(x) {
            v.u64_value().0
        } else {
            x.uint32_value(scope).unwrap() as u64
        }
    };
    let budget = h.cpu.budget.clone();
    let op = n(0);
    let value = n(1);
    match op {
        0 => {
            let ok = budget.take(value);
            if ok && h.cpu.helper && h.cpu.game.manifest.kind == Kind::Js {
                h.scratch_pages += value;
            }
            rv.set_bool(ok);
        }
        1 => {
            if h.cpu.helper && h.cpu.game.manifest.kind == Kind::Js {
                h.scratch_pages -= value;
            }
            budget.give(value);
        }
        2..=4 => {
            let offset = n(if op == 4 { 3 } else { 4 });
            let result = (|| -> Result<u32> {
                let at = value.checked_add(offset).context("invalid atomic offset")?;
                if op == 4 {
                    h.memory.notify(at, n(2) as u32)
                } else {
                    ensure!(h.cpu.worklet != physics::HOOK, "wait in physics worklet");
                    ensure!(h.cpu.game.memory.shared, "wait requires shared memory");
                    let _waiting = crate::debug::waiting(&h.cpu.shared, h.cpu.id);
                    h.memory.wait(at, n(2), op == 3, n(3) as i64)
                }
            })();
            match result {
                Ok(x) => rv.set_uint32(x),
                Err(e) => {
                    let msg = v8::String::new(scope, &e.to_string()).unwrap();
                    scope.throw_exception(msg.into());
                }
            }
        }
        5 => {
            let next = h.entries + value;
            if next <= MAX_TABLE && budget.take(pages(next) - pages(h.entries)) {
                h.reserved = next;
                rv.set_uint32(value as u32)
            } else {
                rv.set_int32(-1)
            }
        }
        6 => {
            if value == u32::MAX as u64 {
                budget.give(pages(h.reserved) - pages(h.entries));
                h.reserved = h.entries;
            } else {
                h.entries = h.reserved
            }
            rv.set_int32(value as i32)
        }
        7 => rv.set_uint32(crate::debug::trace(
            &h.cpu,
            value as u32,
            n(2) as u32,
            n(3) as u128 | ((n(4) as u128) << 64),
        )),
        8 => rv.set_uint32(crate::debug::needed(&h.cpu, value as u32) as u32),
        _ => unreachable!(),
    }
}

pub(super) enum Arg {
    I32(i32),
    I64(u64),
    F64(f64),
}
pub(super) struct Instance {
    agent: Option<Rc<crate::dev::inspect::Agent>>,
    exports: v8::Global<v8::Object>,
    context: v8::Global<v8::Context>,
    isolate: v8::OwnedIsolate,
    limit: Box<HeapLimit>,
    state: State,
    shared: Arc<Shared>,
    pub rank: usize,
}
impl Instance {
    pub fn shared(&self) -> &Shared {
        &self.shared
    }
    pub fn new(cpu: Cpu) -> Result<Self> {
        Self::create(cpu, None)
    }
    fn create(mut cpu: Cpu, child: Option<js::Child>) -> Result<Self> {
        let shared = cpu.shared.clone();
        let module = shared.program.get().unwrap();
        let rank = cpu.rank;
        let limit;
        let max_heap = instance_heap_limit(shared.game.manifest.kind, cpu.helper);
        let mut isolate = isolate(child.is_some() && cpu.worklet == 0, max_heap);
        limit = Box::new(HeapLimit {
            handle: shared.cancel.register(&isolate),
            reached: Default::default(),
        });
        isolate.add_near_heap_limit_callback(
            heap_limit,
            std::ptr::from_ref(&*limit).cast_mut().cast(),
        );
        ensure!(
            shared.budget.take(pages(module.tables)),
            "not enough memory for tables"
        );
        crate::debug::begin(&mut cpu);
        if let Some(p) = &shared.tools.profile {
            p.attach(&mut isolate, cpu.id, &limit.handle);
        }
        let target = shared.tools.inspector.as_ref().map(|t| {
            if rank == 0 && !cpu.helper {
                t.clone()
            } else {
                t.child(
                    format!(
                        "Rank {rank} {}",
                        if cpu.worklet != 0 {
                            "worklet"
                        } else if cpu.helper {
                            "worker"
                        } else {
                            ""
                        }
                    ),
                    child
                        .as_ref()
                        .map_or(shared.game.manifest.entry.as_str(), |c| c.entry.as_str()),
                )
            }
        });
        let state = Rc::new(RefCell::new(Host {
            cpu,
            memory: module.stores[rank].1.clone(),
            error: None,
            entries: module.tables,
            reserved: module.tables,
            scratch_pages: 0,
        }));
        if state.borrow().cpu.worklet == physics::HOOK {
            shared.physics.bind_hook(rank, 0, &limit.handle)?;
        }
        isolate.set_slot(state.clone());
        if module.code.is_none() {
            js::configure(&mut isolate, &shared, rank, child, &limit.handle)?;
        }
        let agent;
        let (context, exports) = {
            v8::scope!(let scope,&mut isolate);
            let ctx = v8::Context::new(scope, Default::default());
            let scope = &mut v8::ContextScope::new(scope, ctx);
            v8::tc_scope!(let scope,scope);
            if shared.tools.profile.is_some() {
                let global = v8::Global::new(scope, ctx);
                scope.set_slot(global);
            }
            agent = target.map(|t| crate::dev::inspect::Agent::attach(scope, &shared, t, &limit.handle));
            let memory = if module.code.is_none() && state.borrow().cpu.helper {
                js::scratch(scope, &state)?
            } else {
                module.stores[rank]
                    .0
                    .object(scope)
                    .context("missing Wasm memory")?
            };
            let imports = v8::Object::new(scope);
            let mut spaces = HashMap::new();
            for (i, b) in module.imports.iter().enumerate() {
                let space = *spaces
                    .entry(&b.ns)
                    .or_insert_with(|| v8::Object::new(scope));
                let id = v8::Integer::new(scope, i as i32);
                let func = v8::Function::builder(dispatch)
                    .data(id.into())
                    .build(scope)
                    .context("host function")?;
                property(scope, space, &b.name, func.into())?;
            }
            for (name, space) in spaces {
                property(scope, imports, name, space.into())?;
            }
            let env = v8::Object::new(scope);
            property(scope, env, "memory", memory)?;
            property(scope, imports, "env", env.into())?;
            let host = v8::Function::new(scope, policy).context("runtime policy")?;
            let exports = if let Some(code) = &module.code {
                let m = v8::WasmModuleObject::from_compiled_module(scope, code)
                    .context("cannot load Wasm")?;
                let boot =
                    script(scope, include_str!("engine/wasm.js")).context("Wasm bootstrap")?;
                let boot = Local::<v8::Function>::try_from(boot)?;
                let recv = v8::undefined(scope);
                boot.call(scope, recv.into(), &[m.into(), imports.into(), host.into()])
            } else {
                js::init(scope, imports, host, &shared)?
            };
            if let Some(e) = state.borrow_mut().error.take() {
                return Err(e);
            }
            let Some(exports) = exports else {
                let msg = scope
                    .stack_trace()
                    .or_else(|| scope.exception())
                    .map(|x| x.to_rust_string_lossy(scope))
                    .unwrap_or_default();
                bail!("V8 instantiation: {msg}")
            };
            let exports = Local::<v8::Object>::try_from(exports)?;
            (v8::Global::new(scope, ctx), v8::Global::new(scope, exports))
        };
        Ok(Self {
            agent,
            context,
            exports,
            isolate,
            limit,
            state,
            rank,
            shared,
        })
    }
    pub fn has(&mut self, name: &str) -> bool {
        v8::scope!(let scope,&mut self.isolate);
        let ctx = Local::new(scope, &self.context);
        let scope = &mut v8::ContextScope::new(scope, ctx);
        let obj = Local::new(scope, &self.exports);
        let key = v8::String::new(scope, name).unwrap();
        obj.get(scope, key.into()).is_some_and(|v| v.is_function())
    }
    pub fn call(&mut self, name: &str, values: &[Arg]) -> Result<i32> {
        v8::scope!(let scope,&mut self.isolate);
        let ctx = Local::new(scope, &self.context);
        let scope = &mut v8::ContextScope::new(scope, ctx);
        v8::tc_scope!(let scope,scope);
        let obj = Local::new(scope, &self.exports);
        let key = v8::String::new(scope, name).unwrap();
        let f =
            Local::<v8::Function>::try_from(obj.get(scope, key.into()).context("missing export")?)?;
        let main_args = [
            Arg::I32(0),
            if self.shared.game.memory.wide {
                Arg::I64(0)
            } else {
                Arg::I32(0)
            },
        ];
        let values = if name == "main" {
            &main_args[..]
        } else {
            values
        };
        let args: Vec<Local<v8::Value>> = values
            .iter()
            .map(|x| match x {
                Arg::I32(n) => v8::Integer::new(scope, *n).into(),
                Arg::I64(n) => v8::BigInt::new_from_u64(scope, *n).into(),
                Arg::F64(n) => v8::Number::new(scope, *n).into(),
            })
            .collect();
        if let Some(a) = &self.agent {
            a.pump();
        }
        let id = self.state.borrow().cpu.id;
        let _active = crate::debug::enter(&self.shared, id);
        let result = f.call(scope, obj.into(), &args);
        if self.shared.game.manifest.kind == Kind::Js && result.is_some() {
            js::checkpoint(scope)?;
        }
        // A failing device job cancels every isolate. Report the originating
        // device error even when V8 interrupted an active startup or frame.
        if let Some(fault) = self.shared.fault.lock().unwrap().as_ref() {
            bail!("{fault}");
        }
        if let Some(e) = self.state.borrow_mut().error.take() {
            return Err(e);
        }
        ensure!(!self.limit.reached.load(Relaxed), "V8 heap limit reached");
        let Some(v) = result else {
            let msg = scope
                .stack_trace()
                .or_else(|| scope.exception())
                .map(|x| x.to_rust_string_lossy(scope))
                .unwrap_or_default();
            let err = anyhow::anyhow!("V8 {name}: {msg}");
            crate::debug::trap(&self.shared, id, &err);
            return Err(err);
        };
        Ok(if v.is_number() {
            v.int32_value(scope).unwrap()
        } else {
            0
        })
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        if let Some(agent) = self.agent.take() {
            v8::scope!(let scope,&mut self.isolate);
            let ctx = Local::new(scope, &self.context);
            let scope = &mut v8::ContextScope::new(scope, ctx);
            agent.finish(scope);
        }
    }
}
