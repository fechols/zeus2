(function (module, imports, policy) {
    const memory = imports.env.memory;
    imports.zeusRuntime = {
        trace:(action,i,lo,hi)=>policy(7,action,i,lo,hi),
        needed:pc=>policy(8,pc),
        grow(delta) {
            const wide = typeof delta === "bigint";
            const pages = wide ? BigInt.asUintN(64, delta) : delta >>> 0;
            const failure = wide ? -1n : -1;
            if (!policy(0, pages)) return failure;
            try { return memory.grow(pages); }
            catch (e) {
                policy(1, pages);
                if (e instanceof RangeError) return failure;
                throw e;
            }
        },
        wait32: (p, v, ns, off) => policy(2, p, v, ns, off),
        wait64: (p, v, ns, off) => policy(3, p, v, ns, off),
        notify: (p, n, off) => policy(4, p, n, off),
        reserveTable: n => policy(5, n),
        finishTable: n => policy(6, n),
    };
    return new WebAssembly.Instance(module, imports).exports;
})