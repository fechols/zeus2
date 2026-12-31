use crate::{
    reservation::Sealed,
    ExternalKind, FuncType, Module, SharedMemory, Target, ValType, code::*, helpers, memory::PAGE,
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicUsize, Ordering},
    },
};

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Value {
    I32(i32),
    I64(i64),
    F32(f32),
    F64(f64),
    V128(u128),
}
impl Value {
    pub fn ty(self) -> ValType {
        match self {
            Self::I32(_) => ValType::I32,
            Self::I64(_) => ValType::I64,
            Self::F32(_) => ValType::F32,
            Self::F64(_) => ValType::F64,
            Self::V128(_) => ValType::V128,
        }
    }
    pub(crate) fn bits(self) -> u128 {
        match self {
            Self::I32(v) => v as u32 as u128,
            Self::I64(v) => v as u64 as u128,
            Self::F32(v) => v.to_bits() as u128,
            Self::F64(v) => v.to_bits() as u128,
            Self::V128(v) => v,
        }
    }
    pub(crate) fn from_bits(ty: ValType, b: u128) -> Result<Self> {
        Ok(match ty {
            ValType::I32 => Self::I32(b as i32),
            ValType::I64 => Self::I64(b as i64),
            ValType::F32 => Self::F32(f32::from_bits(b as u32)),
            ValType::F64 => Self::F64(f64::from_bits(b as u64)),
            ValType::V128 => Self::V128(b),
            _ => bail!("references cannot cross the host boundary"),
        })
    }
}

pub trait WasmValues: Sized {
    fn types() -> Vec<ValType>;
    fn values(self) -> Vec<Value>;
    fn decode(values: &[Value]) -> Result<Self>;
}
pub trait Scalar: Sized {
    const TY: ValType;
    fn value(self) -> Value;
    fn from(value: Value) -> Result<Self>;
}
macro_rules! scalar {
    ($t:ty,$v:ident) => {
        impl Scalar for $t {
            const TY: ValType = ValType::$v;
            fn value(self) -> Value {
                Value::$v(self as _)
            }
            fn from(v: Value) -> Result<Self> {
                if let Value::$v(n) = v {
                    Ok(n as Self)
                } else {
                    bail!("type mismatch")
                }
            }
        }
        impl WasmValues for $t {
            fn types() -> Vec<ValType> {
                vec![Self::TY]
            }
            fn values(self) -> Vec<Value> {
                vec![self.value()]
            }
            fn decode(v: &[Value]) -> Result<Self> {
                ensure!(v.len() == 1, "wrong value count");
                <Self as Scalar>::from(v[0])
            }
        }
    };
}
scalar!(i32, I32);
scalar!(u32, I32);
scalar!(i64, I64);
scalar!(u64, I64);
scalar!(f32, F32);
scalar!(f64, F64);
scalar!(u128, V128);
impl WasmValues for () {
    fn types() -> Vec<ValType> {
        vec![]
    }
    fn values(self) -> Vec<Value> {
        vec![]
    }
    fn decode(v: &[Value]) -> Result<Self> {
        ensure!(v.is_empty(), "expected no values");
        Ok(())
    }
}
macro_rules! tuple {
    ($($i:tt:$t:ident),*)=>{
        impl<$($t:Scalar),*> WasmValues for ($($t,)*){
            fn types()->Vec<ValType>{vec![$($t::TY),*]}
            fn values(self)->Vec<Value>{vec![$(self.$i.value()),*]}
            fn decode(v:&[Value])->Result<Self>{
                ensure!(v.len()==Self::types().len(),"wrong value count");
                Ok(($($t::from(v[$i])?,)*))
            }
        }
    }
}
tuple!(0:A);
tuple!(0:A,1:B);
tuple!(0:A,1:B,2:C);
tuple!(0:A,1:B,2:C,3:D);
tuple!(0:A,1:B,2:C,3:D,4:E);
tuple!(0:A,1:B,2:C,3:D,4:E,5:F);
tuple!(0:A,1:B,2:C,3:D,4:E,5:F,6:G);
tuple!(0:A,1:B,2:C,3:D,4:E,5:F,6:G,7:H);

tuple!(0:A,1:B,2:C,3:D,4:E,5:F,6:G,7:H,8:I);

#[derive(Debug)]
pub struct SourceTrace(pub Vec<u32>);
impl std::fmt::Display for SourceTrace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Wasm source locations")
    }
}

/// Frame slots are borrowed until the hook returns. A scheduler can handle
/// the two blocking primitives itself by filling in their result.
pub enum Event<'a> {
    Enter(u32, u32),
    Step {
        pc: u32,
        slots: &'a [u128],
        globals: &'a [u128],
    },
    Leave,
    Tick,
    Wait {
        addr: u64,
        expected: u64,
        wide: bool,
        timeout: i64,
        result: &'a mut Option<u32>,
    },
    Notify {
        addr: u64,
        count: u32,
        result: &'a mut Option<u32>,
    },
}
type Hook<T> = fn(&mut T, Event<'_>) -> Result<()>;

pub struct Caller<'a, T> {
    pub data: &'a mut T,
    pub memory: &'a SharedMemory,
}
impl<T> Caller<'_, T> {
    pub fn data(&self) -> &T {
        self.data
    }
    pub fn data_mut(&mut self) -> &mut T {
        self.data
    }
}
type Callback<T> = Arc<dyn Fn(Caller<'_, T>, &[Value]) -> Result<Vec<Value>> + Send + Sync>;
type Definition<T> = (FuncType, Callback<T>);
/// Each invocation has its own stack boundary. Raising every live boundary
/// to MAX interrupts guests without another branch on the function path.
#[derive(Clone, Default)]
pub struct Cancellation(Arc<Mutex<Limits>>);
#[derive(Default)]
struct Limits {
    stopped: bool,
    active: Vec<Weak<AtomicUsize>>,
}
impl Cancellation {
    pub fn cancel(&self) {
        let mut limits = self.0.lock().unwrap();
        limits.stopped = true;
        for active in limits.active.drain(..).filter_map(|p| p.upgrade()) {
            active.store(usize::MAX, Ordering::Release);
        }
    }
    fn enter(&self, low: usize) -> Result<Arc<AtomicUsize>> {
        let mut limits = self.0.lock().unwrap();
        ensure!(!limits.stopped, "execution cancelled");
        limits.active.retain(|p| p.strong_count() > 0);
        let bound = Arc::new(AtomicUsize::new(low));
        limits.active.push(Arc::downgrade(&bound));
        Ok(bound)
    }
}

pub struct Linker<T> {
    cancellation: Option<Cancellation>,
    imports: HashMap<(String, String), Definition<T>>,
    memory: Option<SharedMemory>,
    defined_limit: Option<(u64, Arc<crate::Budget>)>,
}
impl<T> Default for Linker<T> {
    fn default() -> Self {
        Self::new()
    }
}
impl<T> Linker<T> {
    pub fn new() -> Self {
        Self {
            imports: HashMap::new(),
            cancellation: None,
            memory: None,
            defined_limit: None,
        }
    }
    /// Interruptible images observe this flag even without calling the host.
    pub fn cancellation(&mut self, token: Cancellation) {
        self.cancellation = Some(token);
    }
    /// Apply the same limits to a module that defines its own memory.
    pub fn limit_defined_memory(&mut self, bytes: u64, budget: Arc<crate::Budget>) {
        self.defined_limit = Some((bytes, budget));
    }
    pub fn memory(&mut self, memory: SharedMemory) -> &mut Self {
        self.memory = Some(memory);
        self
    }
    pub fn func(
        &mut self,
        module: &str,
        name: &str,
        ty: FuncType,
        f: impl Fn(Caller<'_, T>, &[Value]) -> Result<Vec<Value>> + Send + Sync + 'static,
    ) -> &mut Self {
        self.imports
            .insert((module.to_owned(), name.to_owned()), (ty, Arc::new(f)));
        self
    }
    pub fn func_wrap<A: WasmValues, R: WasmValues>(
        &mut self,
        module: &str,
        name: &str,
        f: impl Fn(Caller<'_, T>, A) -> Result<R> + Send + Sync + 'static,
    ) -> &mut Self {
        self.func(
            module,
            name,
            FuncType::new(A::types(), R::types()),
            move |c, p| Ok(f(c, A::decode(p)?)?.values()),
        )
    }
    pub fn check(&self, module: &Module) -> Result<()> {
        for (ns, name, ty) in module.imports() {
            let (actual, _) = self
                .imports
                .get(&(ns.into(), name.into()))
                .with_context(|| format!("missing import {ns}.{name}"))?;
            ensure!(actual == ty, "signature mismatch for {ns}.{name}");
        }
        Ok(())
    }
    pub fn contains(&self, ns: &str, name: &str) -> bool {
        self.imports.contains_key(&(ns.into(), name.into()))
    }
    pub fn instantiate(&self, module: &Module, data: T) -> Result<Instance<T>> {
        self.instantiate_with(module, data, None, None)
    }
    /// Runs the start section on the same stack and with the same hooks
    /// as exported calls. A fiber supplies its own native stack boundary.
    pub fn instantiate_with(
        &self,
        module: &Module,
        data: T,
        low: Option<usize>,
        hook: Option<Hook<T>>,
    ) -> Result<Instance<T>> {
        self.instantiate_with_memory(module, data, low, hook, self.memory.as_ref())
    }

    /// As instantiate_with, binding the import separately for this instance.
    pub fn instantiate_with_memory(
        &self,
        module: &Module,
        data: T,
        low: Option<usize>,
        hook: Option<Hook<T>>,
        imported: Option<&SharedMemory>,
    ) -> Result<Instance<T>> {
        ensure!(
            module.target() == Target::host(),
            "cannot execute a foreign architecture"
        );
        let m = &module.0.meta;
        let mut funcs = Vec::new();
        for (i, key) in m.imports.iter().enumerate() {
            let (ty, f) = self
                .imports
                .get(key)
                .with_context(|| format!("missing import {}.{}", key.0, key.1))?;
            ensure!(
                *ty == *m.sig(i as u32),
                "signature mismatch for {}.{}",
                key.0,
                key.1
            );
            funcs.push(f.clone())
        }
        let memory = match m.memory {
            Some(t) if m.memory_name.is_some() => {
                let mem = imported.cloned().context("missing memory import")?;
                ensure!(
                    mem.len() / PAGE >= t.initial as usize
                        && mem.maximum() / PAGE
                            <= t.maximum.unwrap_or(65536)
                                as usize,
                    "incompatible imported memory"
                );
                mem
            }
            Some(t) => match &self.defined_limit {
                Some((limit, budget)) => SharedMemory::within_budget(t, *limit, Some(budget.clone()))?,
                None => SharedMemory::for_type(t)?,
            },
            None => SharedMemory::new(0, 0)?,
        };
        ensure!(
            module.0.sites.is_empty() || memory.has_guard_pages(),
            "missing wasm32 guard reservation"
        );
        ensure!(
            !memory.needs_sites() || module.0.sparse,
            "sparse memory needs first-touch sites"
        );
        let mut total = 0;
        for (ty, _) in &m.tables {
            ensure!(ty.initial <= MAX_TABLE - total, "table allocation limit");
            total += ty.initial;
        }
        // An instance's tables are of its memory's budget, as its memory
        // is: asked for before any of them is made.
        let mut table_pages = 0;
        ensure!(
            table_room(&memory, &mut table_pages, total as usize),
            "no memory left for the tables"
        );
        let mut tables: Vec<_> = m.tables.iter().map(|(ty, init)| vec![*init; ty.initial as usize]).collect();
        // (Given back if the instance is not made after all, and when it ends.)
        let table_pages = TablePages(memory.clone(), table_pages);
        let mut elems = vec![];
        for (init, items) in &m.elements {
            if let Some((table, offset)) = init {
                let dst = tables[*table]
                    .get_mut(*offset as usize..)
                    .and_then(|s| s.get_mut(..items.len()))
                    .context("element out of bounds")?;
                dst.copy_from_slice(items)
            }
            elems.push(init.is_some())
        }
        let mut segments = vec![];
        for (offset, bytes) in &m.data {
            if let Some(a) = offset {
                memory.check(*a as usize, bytes.len())?
            }
            segments.push(offset.is_some())
        }
        for (offset, bytes) in &m.data {
            if let Some(a) = offset {
                memory.write(*a, bytes)?
            }
        }
        // Never executable, and nothing accessible for 16 MiB either side.
        let stack = crate::reservation::Private::new(module.0.stack_bytes, 16 << 20)?;
        let mut inst = Instance {
            cancellation: self.cancellation.clone(),
            state: State {
                module: module.clone(),
                memory,
                table_views: tables.iter_mut().map(|t| TableView::new(t)).collect(),
                tables,
                elems,
                segments,
                globals: m.globals.clone(),
                pending: 0,
                trace: vec![],
                table_pages,
                exceptions: Default::default(),
                stack: stack.as_ptr() as usize,
                error: None,
            },
            host: Host {
                data,
                // The functions the program's imports resolved to:
                // read-only from here on.
                funcs: Sealed::new(funcs)?,
                hook,
                low,
            },
            stack,
        };
        if let Some(f) = m.start {
            inst.invoke(f, &[])?;
        }
        Ok(inst)
    }
}

/// The most entries in an instance's tables together.
pub(crate) const MAX_TABLE: u64 = crate::intake::limits::TABLE_ENTRIES;
/// The pages of its memory's budget an instance's tables hold.
pub(crate) struct TablePages(SharedMemory, pub u64);
impl Drop for TablePages {
    fn drop(&mut self) {
        self.0.refund(self.1)
    }
}
/// Takes what tables of `entries` entries in all need beyond the `pages`
/// already taken, or says the budget has not that much.
pub(crate) fn table_room(memory: &SharedMemory, pages: &mut u64, entries: usize) -> bool {
    let needs = (entries as u64 * size_of::<u32>() as u64).div_ceil(65536);
    if needs > *pages {
        if !memory.charge(needs - *pages) {
            return false;
        }
        *pages = needs
    }
    true
}
// Keep the storage owned by State. Never expose the layout of Vec to generated code.
#[repr(C)]
pub(crate) struct TableView {
    base: usize,
    len: usize,
}
impl TableView {
    pub fn new(t: &mut [u32]) -> Self {
        Self {
            base: t.as_mut_ptr() as usize,
            len: t.len(),
        }
    }
}
pub(crate) struct State {
    pub table_views: Vec<TableView>,
    pub module: Module,
    pub memory: SharedMemory,
    pub tables: Vec<Vec<u32>>,
    pub table_pages: TablePages,
    pub elems: Vec<bool>,
    pub segments: Vec<bool>,
    pub globals: Vec<u128>,
    pub pending: usize,
    pub trace: Vec<u64>,
    pub exceptions: crate::exceptions::Exceptions,
    /// Where the value stack starts: its frames are from here up.
    pub stack: usize,
    pub error: Option<anyhow::Error>,
}
struct Host<T> {
    hook: Option<Hook<T>>,
    low: Option<usize>,
    data: T,
    funcs: Sealed<Callback<T>>,
}
pub struct Instance<T> {
    cancellation: Option<Cancellation>,
    state: State,
    host: Host<T>,
    stack: crate::reservation::Private,
}

type Entry = unsafe extern "C" fn(*mut Vm, *mut u128) -> u32;
/// One address per slot. The emitter chooses the signature by helper ID.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) union Helper {
    pub call: unsafe extern "C" fn(*mut Vm, *mut u128, u64) -> u32,
    pub bulk: unsafe extern "C" fn(*mut Vm, u32, u32, u32) -> u32,
}
// Both native emitters rely on fixed offsets through the segment flags.
#[repr(C)]
pub(crate) struct Vm {
    pub helpers: *const Helper,
    pub entries: *const usize,
    pub globals: *mut u128,
    pub base: *mut u8,
    pub len: *const AtomicUsize,
    pub end: usize,
    pub low: *const AtomicUsize,
    pub state: *mut State,
    pub tables: *const TableView,
    pub signatures: *const u32,
    pub segments: *mut bool,
    pub elems: *mut bool,
    pub host: *mut (),
    pub event: unsafe fn(*mut (), Event<'_>) -> Result<()>,
    pub invoke: unsafe fn(&mut Vm, *mut u128, u32) -> Result<()>,
    pub rom_end: usize,
    pub rom_pages: usize,
}
const _: () = assert!(std::mem::offset_of!(Vm, low) == 48);
const _: () = assert!(std::mem::offset_of!(Vm, rom_end) == 120);

fn stack_limit() -> Result<usize> {
    #[cfg(windows)]
    let (low, size) = unsafe {
        let (mut low, mut high) = (0, 0);
        windows_sys::Win32::System::Threading::GetCurrentThreadStackLimits(&mut low, &mut high);
        (low, high - low)
    };
    #[cfg(target_os = "macos")]
    let (low, size) = unsafe {
        // Darwin returns the high end of the current downward-growing stack.
        let thread = libc::pthread_self();
        let top = libc::pthread_get_stackaddr_np(thread) as usize;
        let size = libc::pthread_get_stacksize_np(thread);
        ensure!(size != 0 && top >= size, "stack unavailable");
        (top - size, size)
    };
    #[cfg(target_os = "linux")]
    let (low, size) = unsafe {
        let mut attr = std::mem::MaybeUninit::uninit();
        ensure!(
            libc::pthread_getattr_np(libc::pthread_self(), attr.as_mut_ptr()) == 0,
            "stack unavailable"
        );
        let mut attr = attr.assume_init();
        let (mut address, mut size) = (std::ptr::null_mut(), 0);
        let ok = libc::pthread_attr_getstack(&attr, &mut address, &mut size);
        libc::pthread_attr_destroy(&mut attr);
        ensure!(ok == 0, "stack unavailable");
        (address as usize, size)
    };
    // What is kept of the native stack for the embedder's functions: a
    // program may come to its last frame and then call one, and a host
    // call that parses a shader or decodes a file needs far more than a
    // few frames. A megabyte, as a fiber's has, or a quarter of a small
    // thread's stack.
    Ok(low + (size / 4).min(1 << 20))
}
fn encode(args: &[Value], types: &[ValType], slots: &mut [u128]) -> Result<()> {
    ensure!(
        args.len() == types.len() && slots.len() >= args.len(),
        "wrong value count"
    );
    for (i, v) in args.iter().enumerate() {
        ensure!(types[i] == v.ty(), "type mismatch at value {i}");
        slots[i] = v.bits()
    }
    Ok(())
}
fn decode(types: &[ValType], slots: &[u128]) -> Result<Vec<Value>> {
    types
        .iter()
        .zip(slots)
        .map(|(&t, &v)| Value::from_bits(t, v))
        .collect()
}

unsafe fn event<T>(host: *mut (), ev: Event<'_>) -> Result<()> {
    // SAFETY: the active VM has an exclusive borrow of its Host<T>.
    let h = unsafe { &mut *host.cast::<Host<T>>() };
    if let Some(f) = h.hook {
        f(&mut h.data, ev)?;
    }
    Ok(())
}
unsafe fn host_call<T>(vm: &mut Vm, frame: *mut u128, f: u32) -> Result<()> {
    // SAFETY: the instance's exclusive borrow covers this entire invocation.
    let h = unsafe { &mut *vm.host.cast::<Host<T>>() };
    let state = unsafe { &*vm.state };
    // (The number is an immediate of the import's own stub, in sealed code;
    // it is checked all the same.)
    let callback = h.funcs.get(f as usize).context("unknown import")?;
    let ty = state.module.0.meta.sig(f);
    let slots =
        unsafe { std::slice::from_raw_parts_mut(frame, ty.params().len().max(ty.results().len())) };
    let args = decode(ty.params(), slots)?;
    let result = callback(
        Caller {
            data: &mut h.data,
            memory: &state.memory,
        },
        &args,
    )?;
    encode(&result, ty.results(), slots)
}

impl<T> Instance<T> {
    pub fn data(&self) -> &T {
        &self.host.data
    }
    pub fn data_mut(&mut self) -> &mut T {
        &mut self.host.data
    }
    /// The span of this instance's that is read-only for as long as it lives
    /// (its table of host functions), for tests of its protection.
    #[doc(hidden)]
    pub fn sealed(&self) -> Vec<(usize, usize)> {
        vec![self.host.funcs.span()]
    }
    pub fn memory(&self) -> &SharedMemory {
        &self.state.memory
    }
    pub fn call<A: WasmValues, R: WasmValues>(&mut self, name: &str, args: A) -> Result<R> {
        let ty = self
            .state
            .module
            .export_type(name)
            .context("unknown function export")?;
        ensure!(
            ty.params() == A::types() && ty.results() == R::types(),
            "wrong function signature for {name}"
        );
        R::decode(&self.call_values(name, &args.values())?)
    }
    pub fn call_values(&mut self, name: &str, args: &[Value]) -> Result<Vec<Value>> {
        let f = self
            .state
            .module
            .exports()
            .find(|(n, k, _)| *n == name && *k == ExternalKind::Func)
            .with_context(|| format!("unknown function {name}"))?
            .2;
        self.invoke(f, args)
    }
    fn invoke(&mut self, f: u32, args: &[Value]) -> Result<Vec<Value>> {
        let image = &self.state.module.0;
        let sig = image.meta.sig(f);
        ensure!(
            sig.params().len().max(sig.results().len()) <= self.stack.len() / 16,
            "entry frame too large"
        );
        let frame = self.stack.as_mut_ptr().cast::<u128>();
        // SAFETY: the anonymous mapping is page aligned, zero initialized, and
        // only accessed by one invocation. The generated prologues check both stacks.
        encode(args, sig.params(), unsafe {
            std::slice::from_raw_parts_mut(frame, sig.params().len())
        })?;
        let low = match self.host.low {
            Some(low) => low,
            None => stack_limit()?,
        };
        // Live across entry and any suspended fibers. The machine code
        // only reads the aligned word, never the registry or the Arc.
        let local = AtomicUsize::new(low);
        let limit = self
            .cancellation
            .as_ref()
            .map(|t| t.enter(low))
            .transpose()?;
        let (rom_end, rom_pages) = self.state.memory.rom_limits();
        let mut vm = Vm {
            rom_end,
            rom_pages,
            helpers: helpers::HELPERS.as_ptr(),
            entries: image.entries.as_ptr(),
            globals: self.state.globals.as_mut_ptr(),
            base: self.state.memory.base(),
            len: self.state.memory.size_ptr(),
            end: frame as usize + self.stack.len(),
            low: limit.as_deref().unwrap_or(&local),
            event: event::<T>,
            tables: self.state.table_views.as_ptr(),
            signatures: image.signatures.as_ptr(),
            segments: self.state.segments.as_mut_ptr(),
            elems: self.state.elems.as_mut_ptr(),
            state: std::ptr::null_mut(),
            host: (&mut self.host as *mut Host<T>).cast(),
            invoke: host_call::<T>,
        };
        let address = *image.entries.get(f as usize).context("unknown function")?;
        let entry: Entry = unsafe { std::mem::transmute(address) };
        let active = crate::fault::Active {
            vm: std::ptr::addr_of!(vm) as usize,
            base: vm.base as usize,
            memory: self
                .state
                .memory
                .needs_sites()
                .then(|| self.state.memory.clone()),
            code: image.code.as_ptr() as usize,
            sites: image.sites.as_slice(),
        };
        // SAFETY: self.state.module holds the immutable code and site table
        // throughout entry, including across a suspended host call.
        let registration = if image.sites.is_empty() {
            None
        } else {
            Some(unsafe { active.register()? })
        };
        self.state.error = None;
        self.state.pending = 0;
        self.state.trace.clear();
        vm.state = &mut self.state;
        // SAFETY: target, executable mapping, type and resource limits were checked.
        let status = unsafe { entry(&mut vm, frame) };
        drop(registration);
        let mut failed = || -> Result<Vec<Value>> {
            match status {
                OK => decode(self.state.module.0.meta.sig(f).results(), unsafe {
                    std::slice::from_raw_parts(frame, self.stack.len() / 16)
                }),
                TRAP => bail!("unreachable instruction"),
                STACK
                    if limit
                        .as_ref()
                        .is_some_and(|v| v.load(Ordering::Acquire) == usize::MAX) =>
                {
                    bail!("execution cancelled")
                }
                STACK => bail!("stack overflow"),
                BOUNDS if self.state.memory.commit_failed() => bail!("host memory commit failed"),
                BOUNDS => bail!("memory out of bounds"),
                DIV_ZERO => bail!("integer divide by zero"),
                OVERFLOW => bail!("integer overflow"),
                BAD_CONVERSION => bail!("invalid integer conversion"),
                UNALIGNED => bail!("unaligned atomic"),
                TABLE_BOUNDS => bail!("table out of bounds"),
                INVALID_CALL => bail!("invalid indirect call"),
                BAD_SIGNATURE => bail!("indirect call type mismatch"),
                // (Each check follows the instruction it is about, and the
                // next one's place is what the function last noted.)
                CANARY => bail!(
                    "canary: compiled code changed a register that was not its own, in the instruction before offset {:#x} of the module",
                    self.state.trace.first().map_or(0, |v| v >> 32)
                ),
                THROWN => bail!("uncaught WebAssembly exception"),
                _ => Err(self
                    .state
                    .error
                    .take()
                    .unwrap_or_else(|| anyhow::anyhow!("runtime trap"))),
            }
        };
        failed().map_err(|e| {
            let mut frames = String::new();
            for frame in &self.state.trace {
                let index = *frame as u32;
                use std::fmt::Write;
                let _ = write!(
                    frames,
                    "\n  function {index} {}",
                    self.state.module.name(index).unwrap_or("")
                );
            }
            if frames.is_empty() {
                e
            } else {
                e.context(SourceTrace(
                    self.state.trace.iter().map(|v| (v >> 32) as u32).collect(),
                ))
                .context(format!("Wasm backtrace:{frames}"))
            }
        })
    }
}
