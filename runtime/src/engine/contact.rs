//! Synchronous user contact decisions in a separate isolate. There is no
//! event loop, device bootstrap, guest memory, or module loader in this realm.
use super::*;

pub(crate) fn run(sh: &Shared, port: &physics::Port, source: &[u8]) -> Result<()> {
    let mut charge = js::Charge::new(sh, 0)?;
    let limit;
    let mut isolate = isolate(false, DEFAULT_HEAP_LIMIT);
    limit = Box::new(HeapLimit {
        handle: sh.cancel.register(&isolate),
        reached: Default::default(),
    });
    isolate.add_near_heap_limit_callback(heap_limit, std::ptr::from_ref(&*limit).cast_mut().cast());
    isolate.set_allow_wasm_code_generation_callback(js::deny_compile);
    isolate.set_microtasks_policy(v8::MicrotasksPolicy::Explicit);
    port.bind(&limit.handle)?;
    // Start evaluating untrusted code only after the solver arms the timeout.
    let Some(mut req) = port.receive(None) else {
        return Ok(());
    };
    v8::scope!(let scope,&mut isolate);
    let ctx = v8::Context::new(scope, Default::default());
    let scope = &mut v8::ContextScope::new(scope, ctx);
    v8::tc_scope!(let scope,scope);
    script(scope,"delete globalThis.SharedArrayBuffer; delete globalThis.WebAssembly; delete globalThis.Atomics").context("contact realm")?;
    let code = v8::String::new_from_utf8(scope, source, v8::NewStringType::Normal)
        .context("contact code")?;
    let url = v8::String::new(scope, "zeus:contact").unwrap();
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
    let module = v8::script_compiler::compile_module(scope, &mut src).context("contact module")?;
    ensure!(
        module.get_module_requests().length() == 0,
        "imports in contact module"
    );
    ensure!(
        module.instantiate_module(scope, js::resolve) == Some(true) && !module.is_graph_async(),
        "expected synchronous module"
    );
    module.evaluate(scope).context("contact evaluation")?;
    ensure!(
        module.get_status() == v8::ModuleStatus::Evaluated,
        "contact module failed"
    );
    let name = v8::String::new(scope, "default").unwrap();
    let cb = module
        .get_module_namespace()
        .to_object(scope)
        .and_then(|ns| ns.get(scope, name.into()))
        .context("default contact export")?;
    let cb = Local::<v8::Function>::try_from(cb)?;
    let invoke = Local::<v8::Function>::try_from(
        script(
            scope,
            r#"
        ((fn,kind,a,b,bodyA,bodyB,accept,friction,restitution,...v)=>{
            const c={kind,a,b,bodyA,bodyB,accept,friction,restitution,
                normal:v.slice(0,4),point:v.slice(4,8),tangent:v.slice(8)};
            if(fn(c)!==undefined) throw TypeError("A contact hook must return void");
            return [c.accept,c.friction,c.restitution,...c.tangent];
        })"#,
        )
        .context("physics callback")?,
    )?;
    loop {
        {
            let outer: &mut PinScope = scope;
            v8::scope!(let scope,outer);
            let c = &mut req.contact;
            let mut args = vec![cb.into()];
            for value in [c.kind, c.a, c.b, c.body_a, c.body_b, c.accept] {
                args.push(v8::Integer::new_from_unsigned(scope, value).into());
            }
            for value in [c.friction, c.restitution]
                .into_iter()
                .chain(c.normal)
                .chain(c.point)
                .chain(c.tangent)
            {
                args.push(v8::Number::new(scope, value as f64).into());
            }
            let recv = v8::undefined(scope);
            let result = invoke
                .call(scope, recv.into(), &args)
                .context("contact hook failed")?;
            let out = Local::<v8::Array>::try_from(result)?;
            ensure!(out.length() == 7, "contact tangent requires four values");
            let mut nums = [0f32; 7];
            for (i, n) in nums.iter_mut().enumerate() {
                let x = out.get_index(scope, i as u32).context("contact response")?;
                *n = Local::<v8::Number>::try_from(x)?.value() as f32;
            }
            ensure!(
                matches!(nums[0], 0.0 | 1.0 | 2.0),
                "invalid contact decision"
            );
            c.accept = nums[0] as u32;
            c.friction = nums[1];
            c.restitution = nums[2];
            c.tangent.copy_from_slice(&nums[3..]);
            charge.heap(scope)?;
        }
        match port.receive(Some(req.contact)) {
            Some(next) => req = next,
            None => return Ok(()),
        }
    }
}
