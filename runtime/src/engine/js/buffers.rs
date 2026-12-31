//! V8 heap statistics do not attribute a shared backing store to one
//! owner. Carry one reservation with the JS references, queued clones
//! and pending waits, regardless of which isolate exits first.
use super::*;

struct Tracked {
    object: v8::Weak<v8::SharedArrayBuffer>,
    address: usize,
    charge: Arc<Charge>,
}
struct Buffers {
    room: Arc<crate::budget::Budget>,
    tracked: RefCell<Vec<Tracked>>,
}

pub(super) struct SharedStore {
    store: Store,
    charge: Option<Arc<Charge>>,
}

fn address(store: &Store) -> usize {
    store.data().map_or(0, |p| p.as_ptr().addr())
}

impl SharedStore {
    pub fn retain(scope: &PinScope, store: Store) -> Self {
        let at = address(&store);
        let charge = scope.get_slot::<Buffers>().and_then(|pool| {
            pool.tracked
                .borrow()
                .iter()
                .rev()
                .find(|b| b.address == at && !b.object.is_empty())
                .map(|b| b.charge.clone())
        });
        Self { store, charge }
    }
    pub fn receive<'s>(&self, scope: &mut PinScope<'s, '_>) -> Local<'s, v8::SharedArrayBuffer> {
        let b = v8::SharedArrayBuffer::with_backing_store(scope, &self.store);
        if let Some(charge) = &self.charge {
            track(scope, b, address(&self.store), charge.clone());
        }
        b
    }
}
fn track(
    scope: &mut PinScope,
    b: Local<v8::SharedArrayBuffer>,
    address: usize,
    charge: Arc<Charge>,
) {
    let object = v8::Weak::new(scope, b);
    scope
        .get_slot::<Buffers>()
        .unwrap()
        .tracked
        .borrow_mut()
        .push(Tracked {
            object,
            address,
            charge,
        });
}
pub(super) fn sweep(scope: &PinScope) {
    if let Some(pool) = scope.get_slot::<Buffers>() {
        pool.tracked.borrow_mut().retain(|b| !b.object.is_empty());
    }
}
fn allocated(
    scope: &mut PinScope,
    args: v8::FunctionCallbackArguments,
    mut result: v8::ReturnValue,
) {
    if args.length() == 0 {
        // Reject oversized requests before V8 starts allocating. The
        // reservation below also covers concurrent requests on other CPUs.
        sweep(scope);
        result.set_double(scope.get_slot::<Buffers>().unwrap().room.left() as f64 * 65536.);
        return;
    }
    let Ok(b) = Local::<v8::SharedArrayBuffer>::try_from(args.get(0)) else {
        return;
    };
    let store = b.get_backing_store();
    let size = store.max_byte_length();
    if size == 0 {
        return;
    }
    let room = scope.get_slot::<Buffers>().unwrap().room.clone();
    let mut charge = Charge {
        room: Some(room),
        pages: 0,
    };
    if charge.resize(size).is_err() {
        sweep(scope);
        if charge.resize(size).is_err() {
            let msg = v8::String::new(scope, "SharedArrayBuffer exceeds cartridge RAM").unwrap();
            let err = v8::Exception::range_error(scope, msg);
            scope.throw_exception(err);
            return;
        }
    }
    track(scope, b, address(&store), Arc::new(charge));
}

pub(super) fn install(scope: &mut PinScope, sh: &Shared) -> Result<()> {
    let room = sh.budget.clone();
    scope.set_slot(Buffers {
        room,
        tracked: Default::default(),
    });
    let account = v8::Function::new(scope, allocated).context("shared memory accounting")?;
    // Keep V8's own allocator, sandbox, prototype and species behavior.
    // Budget the maximum up front so growing cannot bypass accounting.
    let init = script(
        scope,
        r#"(function(account) {
        const construct=Reflect.construct, trunc=Math.trunc, Limit=RangeError;
        const tracked=new Proxy(SharedArrayBuffer,{
            construct(target,args,newTarget){
                const n=trunc(+args[0] || 0);
                const max=args[1]?.maxByteLength;
                const bound=max===undefined ? n : trunc(+max || 0);
                const free=account();
                if(n>free || bound>free)throw new Limit("SharedArrayBuffer exceeds cartridge RAM");
                const buffer=construct(target,max===undefined?[n]:[n,{maxByteLength:bound}],newTarget);
                account(buffer);
                return buffer;
            }
        });
        Object.defineProperty(SharedArrayBuffer.prototype,"constructor",{value:tracked});
        globalThis.SharedArrayBuffer=tracked;
    })"#,
    )
    .context("shared memory bootstrap")?;
    let receiver = v8::undefined(scope);
    Local::<v8::Function>::try_from(init)?
        .call(scope, receiver.into(), &[account.into()])
        .context("installing shared memory accounting")?;
    Ok(())
}
