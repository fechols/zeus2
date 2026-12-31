//! Regenerate the WebGPU bridge with ZEUS_BLESS=1 cargo test -p zeus-gpu-abi.
//! Run twice when changing structures, so Rust compiles the new offsets.
//! The SDK header and webgpu.json are webgpu-native/webgpu-headers at
//! a1dc77409bb2b8bd80540cbf4b8db219e123e909 (see sdk/include/webgpu/LICENSE).
//! Adapted from SUES's WebGPU generator. No generator is linked into Zeus 2.

use serde_json::Value;
use std::collections::BTreeSet;
use std::fmt::Write;

const JSON: &str = include_str!("webgpu.json");
const HEADER: &str = include_str!("../../sdk/include/webgpu/webgpu.h");

/// Functions `sdk/lib/webgpu.c` writes itself.
const BY_HAND: &[&str] = &[
    "wgpuInstanceRequestAdapter",
    "wgpuAdapterRequestDevice",
    "wgpuBufferMapAsync",
    "wgpuQueueOnSubmittedWorkDone",
    "wgpuDevicePopErrorScope",
    "wgpuDeviceCreateRenderPipelineAsync",
    "wgpuDeviceCreateComputePipelineAsync",
    "wgpuShaderModuleGetCompilationInfo",
    "wgpuDeviceGetLostFuture",
    "wgpuInstanceProcessEvents",
    "wgpuInstanceWaitAny",
    "wgpuBufferGetMappedRange",
    "wgpuBufferGetConstMappedRange",
    "wgpuBufferReadMappedRange",
    "wgpuBufferWriteMappedRange",
    "wgpuBufferUnmap",
    "wgpuBufferDestroy",
    "wgpuBufferRelease",
    "wgpuDeviceRelease",
    "wgpuSurfaceGetCapabilities",
    "wgpuSurfaceGetCurrentTexture",
    "wgpuAdapterGetFeatures",
    "wgpuDeviceGetFeatures",
];

/// A function of the header.
pub struct Function {
    pub name: String,
    pub ret: String,
    /// Type and name.
    pub args: Vec<(String, String)>,
}

/// The header's functions, in its order.
pub fn functions() -> Vec<Function> {
    let mut out = Vec::new();
    for line in HEADER.lines() {
        let Some(rest) = line.strip_prefix("WGPU_EXPORT ") else { continue };
        let Some(rest) = rest.strip_suffix(" WGPU_FUNCTION_ATTRIBUTE;") else { continue };
        let open = rest.find('(').expect("a function's arguments");
        let (ret, name) = rest[..open].trim().rsplit_once(' ').expect("a function's type and name");
        let args = rest[open + 1..rest.rfind(')').unwrap()].trim();
        let args = if args == "void" || args.is_empty() {
            Vec::new()
        } else {
            args.split(',')
                .map(|a| {
                    let a = a.replace("WGPU_NULLABLE", "");
                    let (ty, name) = a.trim().rsplit_once(' ').expect("an argument's type and name");
                    (ty.trim().to_string(), name.to_string())
                })
                .collect()
        };
        let ret = ret.replace("WGPU_NULLABLE", "");
        out.push(Function { name: name.to_string(), ret: ret.trim().to_string(), args });
    }
    out
}

fn json() -> Value {
    serde_json::from_str(JSON).expect("webgpu.json")
}

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

fn name(v: &Value) -> &str {
    v["name"].as_str().expect("a name")
}

/// `texture_view` as `TextureView`.
fn pascal(snake: &str) -> String {
    snake
        .split('_')
        .map(|p| {
            let mut c = p.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default()
        })
        .collect()
}

/// `depth_stencil` as `depthStencil`.
fn camel(snake: &str) -> String {
    let p = pascal(snake);
    let mut c = p.chars();
    c.next().map(|f| f.to_lowercase().chain(c).collect()).unwrap_or_default()
}

/// `entries` as `entry`, `buffers` as `buffer`.
fn singular(snake: &str) -> String {
    match snake.strip_suffix("ies") {
        Some(s) => format!("{s}y"),
        None => snake.strip_suffix('s').unwrap_or(snake).to_string(),
    }
}

/// A name for a Rust constant: `BC7_RGBA_unorm` as `BC7_RGBA_UNORM`, `2D`
/// as `_2D`.
fn constant(snake: &str) -> String {
    let s = snake.to_uppercase();
    if s.starts_with(|c: char| c.is_ascii_digit()) { format!("_{s}") } else { s }
}

/// `wgpuBufferMapAsync` as `BUFFER_MAP_ASYNC`.
fn call_name(function: &str) -> String {
    let s = function.strip_prefix("wgpu").unwrap_or(function);
    let mut out = String::new();
    let mut last_lower = false;
    for c in s.chars() {
        if c.is_ascii_uppercase() && last_lower {
            out.push('_');
        }
        last_lower = c.is_ascii_lowercase() || c.is_ascii_digit();
        out.push(c.to_ascii_uppercase());
    }
    out
}

fn field(snake: &str) -> String {
    let s = snake.to_lowercase();
    match s.as_str() {
        "type" | "loop" | "match" | "ref" | "use" | "mod" | "struct" | "enum" => format!("{s}_"),
        _ => s,
    }
}

/// The header's own numbers: every enumeration's and flag's value by its C
/// name (`WGPUTextureFormat_RGBA8Unorm`).
fn c_values() -> std::collections::HashMap<String, u64> {
    let mut out = std::collections::HashMap::new();
    for line in HEADER.lines() {
        let line = line.trim();
        // `WGPUFoo_Bar = 0x00000001,` and
        // `static const WGPUFoo WGPUFoo_Bar = 0x0000000000000001;`
        let line = line.strip_prefix("static const ").and_then(|l| l.split_once(' ')).map(|(_, l)| l).unwrap_or(line);
        let Some((name, value)) = line.split_once(" = ") else { continue };
        let value = value.trim_end_matches([',', ';']);
        let Some(hex) = value.strip_prefix("0x") else { continue };
        if name.starts_with("WGPU") && name.contains('_') && !name.contains(' ')
            && let Ok(v) = u64::from_str_radix(hex, 16) {
            out.insert(name.to_string(), v);
        }
    }
    out
}

/// The header's `WGPU_..._INIT` macros: for each structure (by its C
/// name), every member's C name and the value the macro gives it. A
/// chain's value is `CHAIN:` and its `sType`.
fn inits() -> std::collections::HashMap<String, Vec<(String, String)>> {
    let mut out = std::collections::HashMap::new();
    let mut lines = HEADER.lines();
    while let Some(line) = lines.next() {
        let Some(rest) = line.strip_prefix("#define WGPU_") else { continue };
        let Some((_, rest)) = rest.split_once("_INIT _wgpu_MAKE_INIT_STRUCT(") else { continue };
        let name = rest.split(',').next().unwrap().to_string();
        let mut members = Vec::new();
        let clean = |v: &str| v.trim_end_matches('\\').trim().trim_end_matches("_wgpu_COMMA").trim().to_string();
        let member = |l: &str| -> Option<(String, String)> {
            let l = l.trim().strip_prefix("/*.")?;
            let (name, value) = l.split_once("=*/")?;
            Some((name.to_string(), clean(value)))
        };
        while let Some(l) = lines.next() {
            if l.trim() == "})" {
                break;
            }
            let Some((m, v)) = member(l) else { panic!("{name}'s initialiser: {l}") };
            if v.starts_with("_wgpu_MAKE_INIT_STRUCT(WGPUChainedStruct") {
                let next = member(lines.next().unwrap()).expect("a chain's next");
                let stype = member(lines.next().unwrap()).expect("a chain's sType");
                assert_eq!((next.0.as_str(), next.1.as_str(), stype.0.as_str()), ("next", "NULL", "sType"));
                lines.next();
                members.push((m, format!("CHAIN:{}", stype.1)));
            } else {
                members.push((m, v));
            }
        }
        out.insert(name, members);
    }
    out
}

/// A value of an initialiser macro, for a member of Rust type `ty`.
fn init_value(v: &str, ty: &str, values: &std::collections::HashMap<String, u64>) -> String {
    let float = ty == "f32" || ty == "f64";
    if let Some(stype) = v.strip_prefix("CHAIN:") {
        return format!("ChainedStruct {{ next: 0, s_type: {} }}", values[stype]);
    }
    if let Some(&n) = values.get(v) {
        return format!("{n:#x}");
    }
    match v {
        "NULL" | "WGPU_FALSE" => "0".into(),
        "WGPU_TRUE" => "1".into(),
        "_wgpu_STRUCT_ZERO_INIT" => "unsafe { core::mem::zeroed() }".into(),
        "WGPU_DEPTH_CLEAR_VALUE_UNDEFINED" => format!("{ty}::NAN"),
        "WGPU_ARRAY_LAYER_COUNT_UNDEFINED" | "WGPU_COPY_STRIDE_UNDEFINED" | "WGPU_DEPTH_SLICE_UNDEFINED" | "WGPU_LIMIT_U32_UNDEFINED"
        | "WGPU_MIP_LEVEL_COUNT_UNDEFINED" | "WGPU_QUERY_SET_INDEX_UNDEFINED" => {
            assert_eq!(ty, "u32", "{v}");
            "u32::MAX".into()
        }
        "WGPU_LIMIT_U64_UNDEFINED" | "WGPU_WHOLE_SIZE" => {
            assert_eq!(ty, "u64", "{v}");
            "u64::MAX".into()
        }
        // `SIZE_MAX`, of a cartridge's `size_t`.
        "WGPU_STRLEN" | "WGPU_WHOLE_MAP_SIZE" => {
            assert_eq!(ty, "Size", "{v}");
            "Size::MAX".into()
        }
        _ if v.starts_with("_wgpu_ENUM_ZERO_INIT(") => "0".into(),
        // Another structure's initialiser: that of this member's type.
        _ if v.starts_with("WGPU_") && v.ends_with("_INIT") => format!("{ty}::INIT"),
        _ if float => {
            let n: f64 = v.trim_end_matches('f').trim_end_matches('.').parse().unwrap_or_else(|_| panic!("a float: {v}"));
            format!("{n:?}")
        }
        _ => {
            let ok = v.strip_prefix("0x").map(|h| u64::from_str_radix(h, 16).is_ok()).unwrap_or_else(|| v.parse::<u64>().is_ok());
            assert!(ok, "an initialiser's value this does not know: {v}");
            v.to_string()
        }
    }
}

/// `webgpu_calls.h`: each function's number.
pub fn calls_header() -> String {
    let mut out = String::from(r#"/* Generated from webgpu.h: do not edit.
   The number of each function of webgpu.h, as the console's GPU device knows it. */
#ifndef ZEUS_WEBGPU_CALLS_H
#define ZEUS_WEBGPU_CALLS_H
#include <stdint.h>
/* Function `function` of webgpu.h with `count` arguments: what it returned. */
__attribute__((import_module("web.v2"), import_name("wgpu")))
uint64_t __wgpu_call(uint32_t function, const uint64_t *args, uint32_t count);
static inline uint64_t __wgpu_f32(float f) { union { float f; uint32_t u; } v = { f }; return v.u; }
static inline uint64_t __wgpu_f64(double d) { union { double d; uint64_t u; } v = { d }; return v.u; }

"#);
    for (i, f) in functions().iter().enumerate() {
        writeln!(out, "#define WGPU_CALL_{} {i}", call_name(&f.name)).unwrap();
    }
    out.push_str("\n#endif\n");
    out
}

/// `webgpu_stubs.c`: the functions that only hand over their arguments.
pub fn stubs() -> String {
    let json = json();
    let objects: BTreeSet<String> = list(&json, "objects").iter().map(|o| format!("WGPU{}", pascal(name(o)))).collect();
    let integers = ["uint32_t", "uint64_t", "int32_t", "size_t", "uint16_t", "WGPUBool", "WGPUStatus"];
    let mut out = String::from(
        "/* Generated from webgpu.h: do not edit.\n   Every function of webgpu.h that only hands its arguments to the console's\n   GPU device. The others are in webgpu.c. */\n#include <webgpu/webgpu.h>\n#include \"webgpu_calls.h\"\n\n\n",
    );
    let enums: BTreeSet<String> = list(&json, "enums")
        .iter()
        .chain(list(&json, "bitflags"))
        .map(|e| format!("WGPU{}", pascal(name(e))))
        .collect();
    for f in functions() {
        if BY_HAND.contains(&f.name.as_str()) {
            continue;
        }
        let params: Vec<String> = f.args.iter().map(|(t, n)| format!("{t} {n}")).collect();
        let values: Vec<String> = f
            .args
            .iter()
            .map(|(t, n)| {
                if t.contains('*') || objects.contains(t) {
                    format!("(uint64_t)(uintptr_t){n}")
                } else if t == "float" {
                    format!("__wgpu_f32({n})")
                } else if t == "double" {
                    format!("__wgpu_f64({n})")
                } else if integers.contains(&t.as_str()) || enums.contains(t) {
                    format!("(uint64_t){n}")
                } else {
                    // A structure by value: where it is.
                    format!("(uint64_t)(uintptr_t)&{n}")
                }
            })
            .collect();
        writeln!(out, "{} {}({}) {{", f.ret, f.name, if params.is_empty() { "void".into() } else { params.join(", ") }).unwrap();
        let call = if values.is_empty() {
            format!("__wgpu_call(WGPU_CALL_{}, 0, 0)", call_name(&f.name))
        } else {
            writeln!(out, "    uint64_t a[] = {{ {} }};", values.join(", ")).unwrap();
            format!("__wgpu_call(WGPU_CALL_{}, a, {})", call_name(&f.name), values.len())
        };
        if f.ret == "void" {
            writeln!(out, "    {call};").unwrap();
        } else if f.ret.contains('*') || objects.contains(&f.ret) || f.ret == "WGPUProc" {
            writeln!(out, "    return ({})(uintptr_t){call};", f.ret).unwrap();
        } else {
            assert!(integers.contains(&f.ret.as_str()) || enums.contains(&f.ret), "{}: what does it return?", f.name);
            writeln!(out, "    return ({}){call};", f.ret).unwrap();
        }
        out.push_str("}\n\n");
    }
    out
}

/// A member's Rust fields (name and type) and its C names, in order. A
/// cartridge's pointers and the header's objects (pointers too) are `Ptr`
/// and its size_t is Size. Both are u32 on WASM32 (ILP32).
/// The header's 64-bit types keep their eight-byte alignment.
fn members(m: &Value) -> Vec<(String, String, String)> {
    let n = name(m);
    let ty = m["type"].as_str().unwrap();
    let pointer = m.get("pointer").is_some();
    if let Some(inner) = ty.strip_prefix("array<") {
        let _ = inner;
        let count = format!("{}_count", singular(n));
        // A `size_t` and a pointer.
        return vec![(field(&count), "Size".into(), camel(&count)), (field(n), "Ptr".into(), camel(n))];
    }
    let rust = if pointer {
        "Ptr".to_string()
    } else if let Some(s) = ty.strip_prefix("struct.") {
        pascal(s)
    } else if let Some(c) = ty.strip_prefix("callback.") {
        let _ = c;
        "CallbackInfo".into()
    } else if ty.starts_with("enum.") {
        "u32".into()
    } else if ty.starts_with("bitflag.") {
        "u64".into()
    } else if ty.starts_with("object.") || ty.starts_with("c_void") {
        // A handle is a pointer to the header.
        "Ptr".into()
    } else {
        match ty {
            "uint32" | "bool" => "u32",
            "int32" => "i32",
            "uint16" => "u16",
            "uint64" => "u64",
            "usize" => "Size",
            "float32" | "nullable_float32" => "f32",
            "float64" | "float64_supertype" => "f64",
            "string_with_default_empty" | "nullable_string" | "out_string" => "StringView",
            other => panic!("webgpu.json has a type this does not know: {other}"),
        }
        .to_string()
    };
    vec![(field(n), rust, camel(n))]
}

/// `abi.rs` and `structs.rs`: what the host knows of the header. The first
/// is what no cartridge's kind changes; the second is compiled once for
/// each kind (`zeus-gpu-abi`'s `abi32` and `abi64`).
pub fn abi() -> (String, String, String) {
    let json = json();
    let functions = functions();
    let mut out = String::from("//! Generated from `webgpu.h`: the functions' numbers, the enumerations, the\n//! flags, and the structures with no pointer or size in them.\n\nuse crate::Plain;\n\n");
    writeln!(out, "/// The header's functions by number.\npub const CALLS: [&str; {}] = [", functions.len()).unwrap();
    for f in &functions {
        writeln!(out, "    \"{}\",", f.name).unwrap();
    }
    out.push_str("];\n\n/// Each function's number: its place in the header.\npub mod call {\n");
    for (i, f) in functions.iter().enumerate() {
        writeln!(out, "    pub const {}: u32 = {i};", call_name(&f.name)).unwrap();
    }
    out.push_str("}\n\n/// The header's enumerations.\n#[allow(non_upper_case_globals)]\npub mod enums {\n");
    for e in list(&json, "enums") {
        writeln!(out, "    pub mod {} {{", field(name(e))).unwrap();
        for (i, entry) in list(e, "entries").iter().enumerate() {
            if !entry.is_null() {
                writeln!(out, "        pub const {}: u32 = {i};", constant(name(entry))).unwrap();
            }
        }
        out.push_str("    }\n");
    }
    out.push_str("}\n\n/// The header's flags.\npub mod flags {\n");
    for b in list(&json, "bitflags") {
        writeln!(out, "    pub mod {} {{", field(name(b))).unwrap();
        let entries = list(b, "entries");
        let value = |n: &str| -> u64 {
            let i = entries.iter().position(|e| name(e) == n).expect("a flag");
            if i == 0 { 0 } else { 1 << (i - 1) }
        };
        for entry in entries {
            let v = match entry.get("value_combination").and_then(Value::as_array) {
                Some(names) => names.iter().fold(0, |v, n| v | value(n.as_str().unwrap())),
                None => value(name(entry)),
            };
            assert!(entry.get("value").is_none_or(Value::is_null), "a flag with a value of its own");
            writeln!(out, "        pub const {}: u64 = {v:#x};", constant(name(entry))).unwrap();
        }
        out.push_str("    }\n");
    }
    out.push_str("}\n\n");

    // Every structure's members, then which structures a cartridge's kind
    // changes: those with a pointer, a `size_t` or an object in them, or
    // with such a structure in them.
    type Field = (String, String, String);
    let mut structs: Vec<(String, Vec<Field>)> = Vec::new();
    for s in list(&json, "structs") {
        let mut fields: Vec<Field> = match s["type"].as_str().unwrap() {
            "extensible" | "extensible_callback_arg" => vec![("next_in_chain".into(), "Ptr".into(), "nextInChain".into())],
            "extension" => vec![("chain".into(), "ChainedStruct".into(), "chain".into())],
            _ => Vec::new(),
        };
        for m in list(s, "members") {
            let ty = m["type"].as_str().unwrap();
            let mut f = members(m);
            if ty == "callback.uncaptured_error" && m.get("pointer").is_none() {
                f[0].1 = "ImmediateCallbackInfo".into();
            }
            fields.extend(f);
        }
        structs.push((pascal(name(s)), fields));
    }
    let mut by_kind: BTreeSet<String> =
        ["Ptr", "Size", "StringView", "ChainedStruct", "CallbackInfo", "ImmediateCallbackInfo"].iter().map(|s| s.to_string()).collect();
    loop {
        let before = by_kind.len();
        for (rust, fields) in &structs {
            if fields.iter().any(|(_, ty, _)| by_kind.contains(ty)) {
                by_kind.insert(rust.clone());
            }
        }
        if by_kind.len() == before {
            break;
        }
    }

    let mut pointers = String::from("//! Generated from `webgpu.h`: the header's structures that hold a pointer, a\n//! `size_t` or an object, as a cartridge lays them out (`Ptr` and `Size` are its own).\n\nuse super::{CallbackInfo, ChainedStruct, ImmediateCallbackInfo, Ptr, Size, StringView};\nuse crate::Plain;\nuse crate::abi::*;\n\n");
    let mut layout = String::new();
    let (inits, values) = (inits(), c_values());
    for (rust, fields) in &structs {
        let out = if by_kind.contains(rust) { &mut pointers } else { &mut out };
        writeln!(out, "/// `WGPU{rust}`.\n#[repr(C)]\n#[derive(Clone, Copy, Debug, Default)]\npub struct {rust} {{").unwrap();
        for (f, ty, _) in fields {
            writeln!(out, "    pub {f}: {ty},").unwrap();
        }
        writeln!(out, "}}\nunsafe impl Plain for {rust} {{}}").unwrap();
        // The header's initialiser, which is not all zeros.
        if let Some(init) = inits.get(&format!("WGPU{rust}")) {
            assert_eq!(init.len(), fields.len(), "WGPU{rust}'s initialiser and its members");
            writeln!(out, "impl {rust} {{\n    /// `WGPU_..._INIT`: the header's initialiser.\n    pub const INIT: Self = Self {{").unwrap();
            for ((f, ty, c), (member, v)) in fields.iter().zip(init) {
                assert_eq!(c, member, "WGPU{rust}'s initialiser is in the members' order");
                writeln!(out, "        {f}: {},", init_value(v, ty, &values)).unwrap();
            }
            out.push_str("    };\n}\n");
        }
        out.push('\n');
        writeln!(layout, "        Layout {{ name: \"WGPU{rust}\", size: size_of::<{rust}>(), members: vec![").unwrap();
        for (f, _, c) in fields {
            writeln!(layout, "            (\"{c}\", offset_of!({rust}, {f})),").unwrap();
        }
        layout.push_str("        ] },\n");
    }
    // What `zeus-gpu-abi` writes by hand, for the cartridge's compiler to
    // check too.
    layout.push_str("        Layout { name: \"WGPUStringView\", size: size_of::<StringView>(), members: vec![(\"data\", offset_of!(StringView, data)), (\"length\", offset_of!(StringView, length))] },\n");
    layout.push_str("        Layout { name: \"WGPUChainedStruct\", size: size_of::<ChainedStruct>(), members: vec![(\"next\", offset_of!(ChainedStruct, next)), (\"sType\", offset_of!(ChainedStruct, s_type))] },\n");
    for c in list(&json, "callbacks") {
        let (c, rust) = (pascal(name(c)), if name(c) == "uncaptured_error" { "ImmediateCallbackInfo" } else { "CallbackInfo" });
        let mut members = vec![("nextInChain", "next_in_chain"), ("mode", "mode"), ("callback", "callback"), ("userdata1", "userdata1"), ("userdata2", "userdata2")];
        if rust == "ImmediateCallbackInfo" {
            members.remove(1);
        }
        let members: Vec<String> = members.iter().map(|(c, f)| format!("(\"{c}\", offset_of!({rust}, {f}))")).collect();
        writeln!(layout, "        Layout {{ name: \"WGPU{c}CallbackInfo\", size: size_of::<{rust}>(), members: vec![{}] }},", members.join(", ")).unwrap();
    }
    pointers.pop(); // One final newline after the last structure.
    (out, pointers, format!("// Generated layout probes. Compiled for WASM32 by this test.\nvec![\n{layout}]\n"))
}

struct Layout {
    name: &'static str,
    size: usize,
    members: Vec<(&'static str, usize)>,
}

fn wide() -> Vec<Layout> {
    use std::mem::{offset_of, size_of};
    use zeus_gpu_abi::abi64::*;
    include!("layout.in")
}

fn narrow() -> Vec<Layout> {
    use std::mem::{offset_of, size_of};
    use zeus_gpu_abi::abi32::*;
    include!("layout.in")
}

/// A structure as `layout_header` takes it: its C name, its size, and each
/// member's name and place.
pub type Laid = (String, usize, Vec<(String, usize)>);

/// Compile-time C assertions for size and every member offset in WASM32.
pub fn layout_header(layout: &[Laid]) -> String {
    let mut out = String::from(
        "/* Generated by gpu-abi/tests/generated.rs. Do not edit. */\n#include <stddef.h>\n#include <webgpu/webgpu.h>\n_Static_assert(sizeof(void *) == 4, \"Zeus 2 requires wasm32\");\n",
    );
    for (name, size, members) in layout {
        writeln!(out, "_Static_assert(sizeof({name}) == {size}, \"{name}\");").unwrap();
        for (member, offset) in members {
            writeln!(out, "_Static_assert(offsetof({name}, {member}) == {offset}, \"{name}.{member}\");").unwrap();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    fn current(path: &str, want: String) {
        let manifest = std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into());
        let path = Path::new(&manifest).join("..").join(path);
        if std::env::var_os("ZEUS_BLESS").is_some() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &want).unwrap();
        }
        let have = std::fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
        assert!(have == want, "{} is stale: run ZEUS_BLESS=1 cargo test -p zeus-gpu-abi", path.display());
    }

    #[test]
    fn the_bridge_to_webgpu_is_current() {
        current("sdk/lib/webgpu_calls.h", super::calls_header());
        current("sdk/lib/webgpu_stubs.c", super::stubs());
        let (abi, structs, layout) = super::abi();
        current("gpu-abi/src/abi.rs", abi);
        current("gpu-abi/src/structs.rs", structs);
        current("gpu-abi/tests/layout.in", layout);
    }

    /// Made from the structures as the host compiled them, so it follows
    /// `abi.rs` and `structs.rs` by one build.
    #[test]
    fn the_layout_a_cartridge_checks_is_current() {
        let laid = |layout: Vec<super::Layout>| -> Vec<super::Laid> {
            layout.into_iter().map(|l| (l.name.to_string(), l.size, l.members.into_iter().map(|(m, o)| (m.to_string(), o)).collect())).collect()
        };
        current("sdk/lib/webgpu_layout.h", super::layout_header(&laid(super::narrow())));
        current("sdk/lib/webgpu_layout64.h", super::layout_header(&laid(super::wide()))
            .replace("sizeof(void *) == 4", "sizeof(void *) == 8").replace("wasm32", "wasm64"));
    }

    #[test]
    fn every_function_has_a_number() {
        let f = super::functions();
        assert_eq!(f.len(), 200, "the Zeus subset of the pinned header's functions");
        assert_eq!(f[0].name, "wgpuCreateInstance");
    }
}
