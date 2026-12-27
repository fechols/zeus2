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
        fn signature(ns: &str, name: &str, ty: &FuncType, $ptr: ValType) -> bool {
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
    ("web", "asset") => [p,p,I64,p,p], [I64];
    ("web", "fonts") => [p,p], [p];
    ("web", "font") => [p,I64,p,p], [I64];
    ("web", "estimate") => [p], [];
    ("web", "key_label") => [I32,p,p], [p];
    ("web", "compression") => [I32,I32,p,p], [I64];
    ("web", "file_read") => [p,p,p,p], [I64];
    ("web", "file_write") => [p,p,p,p], [I32];
    ("web", "file_remove") => [p,p,I32], [I32];
    ("web", "file_mkdir") => [p,p], [I32];
    ("web", "file_list") => [p,p,p,p], [I64];
    ("web", "gamepads") => [p,p], [p];
    ("web", "input_tick") => [p,I32], [I32];
    ("web", "event") => [p], [I32];
    ("web", "effect") => [I32,I32,F64,F64,F64,F64], [];
    ("web", "pointer_lock") => [I32], [];
    ("web", "keyboard") => [I32], [];
    ("web", "sensor") => [I32,I32], [];
    ("web", "sensor_read") => [I32,p], [I32];
    ("web", "wgpu") => [I32,p,I32], [I64];
    ("web", "audio") => [I32,p,I32], [I64];
    ("web", "codecs") => [I32,p,I32], [I64];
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

fn wasi(name: &str, ty: &FuncType, p: ValType) -> bool {
    let args: &[ValType] = match name {
        "clock_time_get" => &[I32, I64, p],
        "fd_read" | "fd_write" => &[I32, p, p, p],
        "fd_fdstat_get" | "fd_filestat_get" | "fd_prestat_get" | "fd_tell" => &[I32, p],
        "fd_seek" => &[I32, I64, I32, p],
        "fd_close" | "fd_sync" | "fd_datasync" => &[I32],
        "args_get" | "args_sizes_get" | "environ_get" | "environ_sizes_get" | "random_get" => {
            &[p, p]
        }
        "proc_exit" => return matches_type(ty, &[I32], &[]),
        "sched_yield" => &[],
        // libc can link these preview 1 stubs. They only return BADF or NOSYS.
        "clock_res_get" | "fd_fdstat_set_flags" | "fd_renumber" => &[I32, I32],
        "fd_advise" => &[I32, I64, I64, I32],
        "fd_allocate" | "fd_fdstat_set_rights" => &[I32, I64, I64],
        "fd_filestat_set_size" => &[I32, I64],
        "fd_filestat_set_times" => &[I32, I64, I64, I32],
        "fd_pread" | "fd_pwrite" | "fd_readdir" => &[I32, p, p, I64, p],
        "fd_prestat_dir_name" | "path_create_directory" | "path_remove_directory"
        | "path_unlink_file" => &[I32, p, p],
        "path_filestat_get" | "path_symlink" => &[I32; 5],
        "path_filestat_set_times" => &[I32, I32, p, p, I64, I64, I32],
        "path_link" => &[I32; 7],
        "path_open" => &[I32, I32, p, p, I32, I64, I64, I32, p],
        "path_readlink" | "path_rename" => &[I32; 6],
        "poll_oneoff" => &[p; 4],
        "proc_raise" => &[I32],
        _ => return false,
    };
    matches_type(ty, args, &[I32])
}

pub(super) fn contract(types: TypesRef<'_>, memory: MemoryType) -> Result<bool> {
    let p = I32;
    let mut imported = None;
    let mut threads = false;
    for (ns, name, entity) in types.core_imports().unwrap() {
        match entity {
            EntityType::Memory(_) => imported = Some((ns, name)),
            EntityType::Func(id) => {
                ensure!(
                    ns == "wasi_snapshot_preview1" || IMPORTS.contains(&(ns, name)),
                    "unknown import {ns}.{name}"
                );
                let ty = types[id].unwrap_func();
                ensure!(
                    signature(ns, name, ty, p),
                    "wrong signature for {ns}.{name}: {ty}"
                );
                threads |= (ns, name) == ("wasi", "thread-spawn");
            }
            _ => bail!("unsupported import {ns}.{name}"),
        }
    }
    if let Some(pair) = imported {
        ensure!(pair == ("env", "memory"), "expected imported memory env.memory");
    }
    let (mut main, mut thread_entry) = (false, false);
    for (name, entity) in types.core_exports().unwrap() {
        let EntityType::Func(id) = entity else {
            ensure!(
                !matches!(
                    name,
                    "main" | "__web_frame" | "_initialize" | "__web_active" | "wasi_thread_start"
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
            "__web_active" => matches_type(ty, &[], &[I32]),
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
