//! Check the host ABI against wasmparser's already validated type information.
use anyhow::{Result, bail, ensure};
use wasmparser::{
    FuncType, MemoryType,
    ValType::{self, F64, I32, I64},
    types::{EntityType, TypesRef},
};

macro_rules! imports {
    ($ptr:ident; $(($module:literal, $name:literal) => $args:expr, $results:expr;)*) => {
        pub const IMPORTS: &[(&str, &str)] = &[$(($module, $name)),*];
        pub fn signature(ns:&str,name:&str,wide:bool)->Option<FuncType> {
            let $ptr=if wide {I64} else {I32};
            match (ns,name) {
                $(($module,$name) => Some(FuncType::new($args,$results)),)*
                _=>None,
            }
        }
        /// Both the packer and the final linker enforce this same width-specific ABI.
        pub fn accepts_import(ns: &str, name: &str, ty: &FuncType, wide: bool) -> bool {
            let $ptr = if wide { I64 } else { I32 };
            match (ns, name) {
                $(($module, $name) => matches_type(ty, &$args, &$results),)*
                ("wasi_snapshot_preview1", name) => wasi(name, ty, $ptr),
                _ => false,
            }
        }
    };
}

imports!(p;
    ("web", "now") => [], [F64];
    ("web", "log") => [p,p], [];
    ("web", "close") => [], [];
    ("web", "hidden") => [], [I32];
    ("web", "language") => [p,p], [p];
    ("web", "inner") => [I32], [I32];
    ("web.v2", "prepare") => [I32,p,I32], [I64];
    ("web.v2", "operation") => [I32,I32,p,p,I64,I64], [I64];
    ("web", "gamepads") => [p,p], [p];
    ("web", "input_tick") => [p,I32], [I32];
    ("web", "event") => [p], [I32];
    ("web.v2", "effect") => [I32,I32,F64,F64,F64,F64], [I32];
    ("web.v2", "pointer_lock") => [I32], [I32];
    ("web", "keyboard") => [I32], [];
    ("web", "sensor") => [I32,I32], [];
    ("web", "sensor_read") => [I32,p], [I32];
    ("web.v2", "wgpu") => [I32,p,I32], [I64];
    ("web.v2", "audio") => [I32,p,I32], [I64];
    ("web.v2", "codecs") => [I32,p,I32], [I64];
    ("web.v2", "demux") => [p,p,I64,p,p], [I64];
    ("zeus", "rapier2d_call") => [I32,p,I32], [I64];
    ("zeus", "rapier3d_call") => [I32,p,I32], [I64];
    ("zeus", "physics_next") => [], [I32];
    ("zeus", "physics_wait") => [I32,p], [I32];
    ("zeus", "physics_module") => [p,p], [I32];
    ("zeus", "attract") => [], [I32];
    ("zeus", "loading") => [I32], [];
    ("zeus", "scaling") => [I32], [I32];
    ("zeus", "gpu_memory") => [p], [I32];
    ("zeus", "rank") => [], [I32];
    ("zeus", "ranks") => [], [I32];
    ("zeus", "frame_rank") => [I32], [I32];
    ("zeus", "turbo") => [I32,I32,I32,p,I32,p], [I32];
    ("zeus", "wait") => [p,I32,I64], [I32];
    ("zeus", "wake") => [p,I32], [I32];
    ("zeus", "cpu_free") => [], [];
    ("wasi", "thread-spawn") => [p], [I32];
);

fn matches_type(ty: &FuncType, args: &[ValType], results: &[ValType]) -> bool {
    ty.params() == args && ty.results() == results
}

pub fn knows_wasi(name: &str) -> bool {
    wasi_args(name, I32).is_some()
}

fn wasi(name: &str, ty: &FuncType, p: ValType) -> bool {
    let results: &[ValType] = if name == "proc_exit" { &[] } else { &[I32] };
    wasi_args(name, p).is_some_and(|args| matches_type(ty, &args, results))
}

#[allow(non_snake_case)]
fn wasi_args(name: &str, P: ValType) -> Option<Vec<ValType>> {
    let args: &[ValType] = match name {
        "clock_time_get" => &[I32, I64, P],
        "fd_read" | "fd_write" => &[I32, P, P, P],
        "fd_fdstat_get" | "fd_filestat_get" | "fd_prestat_get" | "fd_tell" => &[I32, P],
        "fd_seek" => &[I32, I64, I32, P],
        "fd_close" | "fd_sync" | "fd_datasync" => &[I32],
        "args_get" | "args_sizes_get" | "environ_get" | "environ_sizes_get" | "random_get" => {
            &[P, P]
        }
        "proc_exit" => &[I32],
        "sched_yield" => &[],
        // libc can link these preview 1 stubs. They only return BADF or NOSYS.
        "clock_res_get" => &[I32, P],
        "fd_fdstat_set_flags" | "fd_renumber" => &[I32, I32],
        "fd_advise" => &[I32, I64, I64, I32],
        "fd_allocate" | "fd_fdstat_set_rights" => &[I32, I64, I64],
        "fd_filestat_set_size" => &[I32, I64],
        "fd_filestat_set_times" => &[I32, I64, I64, I32],
        "fd_pread" | "fd_pwrite" | "fd_readdir" => &[I32, P, P, I64, P],
        "fd_prestat_dir_name"
        | "path_create_directory"
        | "path_remove_directory"
        | "path_unlink_file" => &[I32, P, P],
        "path_filestat_get" => &[I32, I32, P, P, P],
        "path_symlink" => &[P, P, I32, P, P],
        "path_filestat_set_times" => &[I32, I32, P, P, I64, I64, I32],
        "path_link" => &[I32, I32, P, P, I32, P, P],
        "path_open" => &[I32, I32, P, P, I32, I64, I64, I32, P],
        "path_readlink" => &[I32, P, P, P, P, P],
        "path_rename" => &[I32, P, P, I32, P, P],
        "poll_oneoff" => &[P; 4],
        "proc_raise" => &[I32],
        _ => return None,
    };
    Some(args.to_vec())
}

pub(super) fn contract(types: TypesRef<'_>, memory: MemoryType) -> Result<bool> {
    let p = if memory.memory64 { I64 } else { I32 };
    let mut imported = None;
    let mut threads = false;
    for (ns, name, entity) in types.core_imports().unwrap() {
        match entity {
            EntityType::Memory(_) => imported = Some((ns, name)),
            EntityType::Func(id) => {
                ensure!(
                    ns == "wasi_snapshot_preview1" || IMPORTS.contains(&(ns, name)),
                    "unknown import {ns}.{name}. Rebuild the game with the current Zeus SDK and repack it"
                );
                let ty = types[id].unwrap_func();
                ensure!(
                    accepts_import(ns, name, ty, memory.memory64),
                    "wrong signature for {ns}.{name}: {ty}"
                );
                threads |= (ns, name) == ("wasi", "thread-spawn");
            }
            _ => bail!("unsupported import {ns}.{name}"),
        }
    }
    if let Some(pair) = imported {
        ensure!(
            pair == ("env", "memory"),
            "expected imported memory env.memory"
        );
    }
    let (mut main, mut thread_entry) = (false, false);
    for (name, entity) in types.core_exports().unwrap() {
        let EntityType::Func(id) = entity else {
            ensure!(
                !matches!(
                    name,
                    "main"
                        | "__web_frame"
                        | "_initialize"
                        | "__web_active"
                        | "__web_start"
                        | "__web_pump"
                        | "__web_pending"
                        | "wasi_thread_start"
                ),
                "expected a function for export {name}"
            );
            continue;
        };
        let ty = types[id].unwrap_func();
        let valid = match name {
            "main" => {
                main = true;
                (ty.params().is_empty() || ty.params() == [I32, p])
                    && (ty.results().is_empty() || ty.results() == [I32])
            }
            "__web_active" | "__web_start" | "__web_pump" | "__web_pending" => {
                matches_type(ty, &[], &[I32])
            }
            "_initialize" => matches_type(ty, &[], &[]),
            "__web_frame" => matches_type(ty, &[F64], &[]),
            "wasi_thread_start" => {
                thread_entry = true;
                matches_type(ty, &[I32, p], &[])
            }
            _ => continue,
        };
        ensure!(valid, "wrong signature for export {name}: {ty}");
    }
    ensure!(main, "cart must export main");
    ensure!(
        (!threads || thread_entry) && (!thread_entry || imported.is_some() && memory.shared),
        "thread-spawn needs a shared memory import and wasi_thread_start"
    );
    Ok(imported.is_some())
}
