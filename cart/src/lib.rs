//! Version 3 cartridges are checked Zstd frames over an immutable snapshot.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};
#[cfg(feature = "tool")]
use std::{fs::File, path::Path};
use wasmparser::{Parser, Validator};
mod archive;
#[cfg(feature = "models")]
pub mod model;
mod display;
pub use display::{AspectRatio, Scaling};
#[cfg(feature = "tool")]
mod ktx;
#[cfg(feature = "tool")]
mod pack;
#[cfg(feature = "tool")]
pub use pack::PackOptions;
pub use archive::CART_LIMIT;
pub mod zstd;

mod program;
pub use program::{IMPORTS, accepts_import, knows_wasi, signature};
pub mod shader;
pub mod texture;
const MANIFEST: &str = "manifest.json";
const CODE_LIMIT: usize = 1 << 30;
const MAX_PAGES: u64 = 65536;
pub const MAX_PAGES64: u64 = 262144;

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Wasm32,
    Wasm64,
    Js,
}
impl Kind {
    fn legacy(&self) -> bool { *self == Self::Wasm32 }
}


/// Preferred buffering for the console's FIFO display swapchain.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Buffering {
    #[default]
    Triple,
    Double,
}
impl Buffering {
    fn is_triple(&self) -> bool {
        *self == Self::Triple
    }

    // Serde also accepts {"double":null} for a unit variant. The manifest
    // only takes the name.
    fn from_name<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::IntoDeserializer;
        Self::deserialize(String::deserialize(d)?.into_deserializer())
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub version: u32,
    pub id: String,
    #[serde(default, skip_serializing_if = "Kind::legacy")]
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modules: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workers: Vec<String>,
    #[serde(default, rename = "audioWorklets", skip_serializing_if = "Vec::is_empty")]
    pub audio_worklets: Vec<String>,
    #[serde(default, rename = "physicsWorklets", skip_serializing_if = "Vec::is_empty")]
    pub physics_worklets: Vec<String>,
    #[serde(default, rename = "wasmHelpers", skip_serializing_if = "Vec::is_empty")]
    pub wasm_helpers: Vec<String>,
    pub entry: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub turbo: bool,
    #[serde(default, deserialize_with = "Buffering::from_name", skip_serializing_if = "Buffering::is_triple")]
    pub buffering: Buffering,
    #[serde(default, rename = "renderHeight", skip_serializing_if = "Option::is_none")]
    pub render_height: Option<u32>,
    #[serde(default, rename = "aspectRatio", deserialize_with = "AspectRatio::optional", skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<AspectRatio>,
    #[serde(default, rename = "maxAspectRatio", deserialize_with = "AspectRatio::optional", skip_serializing_if = "Option::is_none")]
    pub max_aspect_ratio: Option<AspectRatio>,
    #[serde(default, deserialize_with = "Scaling::from_name", skip_serializing_if = "Scaling::is_default")]
    pub scaling: Scaling,
    #[serde(default = "display::sharpness", rename = "fsrSharpness", skip_serializing_if = "display::default_sharpness")]
    pub fsr_sharpness: f32,
    /// Every SPIR-V 1.6 module in the cart. All are built before play.
    #[serde(default)]
    pub shaders: Vec<String>,
    /// Pipeline recipes to build before play, recorded by a development run.
    #[serde(default)]
    pub pipelines: Option<String>,
    pub title: String,
    pub age: u8,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub content: Vec<String>,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub translations: BTreeMap<String, Translation>,
    #[serde(default)]
    pub textures: BTreeMap<String, texture::Texture>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Translation {
    pub title: String,
    #[serde(default)]
    pub description: String,
}
impl Manifest {
    pub fn localized(&self, locale: &str) -> (&str, &str) {
        match self
            .translations
            .get(locale)
            .or_else(|| self.translations.get(locale.split('-').next()?))
        {
            Some(t) => (&t.title, &t.description),
            None => (&self.title, &self.description),
        }
    }
    /// What the console holds of any manifest before it shows or keeps it:
    /// the version, an id of letters, a rating, and texts it has room for.
    /// The console checks this again in its own process: what a game's
    /// process says of its manifest is not trusted more than the game.
    pub fn check(&self) -> Result<()> {
        let m = self;
        ensure!(m.version == 3, "expected manifest version 3, repack with zeus-cart");
        ensure!(valid_path(&m.entry), "invalid entry path");
        let js = |p: &str| valid_path(p) && (p.ends_with(".js") || p.ends_with(".mjs"));
        let mut names = std::collections::HashSet::from([&m.entry]);
        if m.kind == Kind::Js {
            ensure!(js(&m.entry), "expected a JS module entry");
            ensure!(!m.turbo || m.workers.is_empty(), "Turbo ranks cannot start Workers");
            for path in m.modules.iter().chain(&m.workers).chain(&m.audio_worklets).chain(&m.physics_worklets) {
                ensure!(js(path) && names.insert(path), "invalid or duplicate script {path}");
            }
            for path in &m.wasm_helpers {
                ensure!(valid_path(path) && path.ends_with(".wasm") && names.insert(path), "invalid or duplicate helper {path}");
            }
        } else {
            ensure!(m.entry.ends_with(".wasm"), "expected a .wasm entry");
            ensure!(m.modules.is_empty() && m.workers.is_empty() && m.audio_worklets.is_empty() && m.physics_worklets.is_empty() && m.wasm_helpers.is_empty(),
                    "only JS cartridges declare additional code");
        }
        ensure!(m.render_height.is_none_or(|h| (1..=2160).contains(&h)), "renderHeight must be 1 to 2160");
        ensure!(m.aspect_ratio.is_none() || m.max_aspect_ratio.is_none(), "choose either aspectRatio or maxAspectRatio");
        ensure!((0.0..=1.0).contains(&m.fsr_sharpness), "fsrSharpness must be 0 to 1");
        ensure!(
            m.age <= 18
                && !m.id.is_empty()
                && m.id.len() <= 128
                && m.id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
                && !m.title.trim().is_empty(),
            "invalid version, id, title or age"
        );
        let texts = std::iter::once((&m.title, &m.description)).chain(m.translations.values().map(|t| (&t.title, &t.description)));
        ensure!(
            texts.into_iter().all(|(title, description)| shown(title, 100, false) && shown(description, 2000, true))
                && m.content.len() <= 16
                && m.content.iter().all(|c| shown(c, 40, false))
                && m.translations.len() <= 64
                && m.translations.keys().all(|k| shown(k, 16, false)),
            "a title of 100 characters, a description of 2000 and 16 content notes of 40 at most, with no control characters"
        );
        Ok(())
    }
}
/// Text the console draws on its shelf: of a length it has room for, and
/// with nothing in it that moves or hides what is beside it (a control
/// character, or one that turns the direction of the text around).
fn shown(text: &str, most: usize, lines: bool) -> bool {
    text.chars().count() <= most
        && !text.chars().any(|c| c.is_control() && !(lines && c == '\n') || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
}
pub fn valid_path(path: &str) -> bool {
    path.len() <= 1024
        && path.split('/').all(|s| {
            !matches!(s, "" | "." | "..")
                && s.len() <= 255
                && !s.ends_with(['.', ' '])
                && !s.contains(['\\', ':', '?', '#', '%', '*', '"', '<', '>', '|'])
                && !s.chars().any(char::is_control)
        })
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Memory {
    pub wide: bool,
    pub imported: bool,
    pub shared: bool,
    pub initial: u64,
    pub maximum: u64,
}

/// The cartridge profile is checked before any host imports are added.
pub fn features() -> wasmparser::WasmFeatures {
    use wasmparser::WasmFeatures as F;
    F::FLOATS
        | F::MUTABLE_GLOBAL
        | F::SATURATING_FLOAT_TO_INT
        | F::SIGN_EXTENSION
        | F::MULTI_VALUE
        | F::BULK_MEMORY
        | F::REFERENCE_TYPES
        | F::SIMD
        | F::RELAXED_SIMD
        | F::THREADS
        | F::EXCEPTIONS
        | F::EXTENDED_CONST
        | F::MEMORY64
}

/// Check the actual memory index type, including compact imports. Never infer it
/// from a filename, a custom section or the width of a table.
pub fn program(bytes: &[u8]) -> Result<Memory> {
    ensure!(bytes.len() <= CODE_LIMIT, "module exceeds 1 GiB");
    ensure!(
        Parser::is_core_wasm(bytes),
        "expected a core WebAssembly module"
    );
    let types = Validator::new_with_features(features()).validate_all(bytes)?;
    let types = types.as_ref();
    ensure!(types.memory_count() == 1, "expected exactly one memory");
    let m = types.memory_at(0);
    let imported = program::contract(types, m)?;
    let most = if m.memory64 { MAX_PAGES64 } else { MAX_PAGES };
    ensure!(!m.memory64 || imported && m.shared && m.maximum.is_some(), "wasm64 needs a bounded shared env.memory import");
    ensure!(m.memory64 || (0..types.table_count()).all(|i| !types.table_at(i).table64), "table64 requires wasm64");
    ensure!(
        m.initial <= most
            && m.maximum.unwrap_or(most) <= most
            && m.page_size_log2.is_none(),
        "memory exceeds the address space"
    );
    Ok(Memory {
        wide: m.memory64,
        imported,
        shared: m.shared,
        initial: m.initial,
        maximum: m.maximum.unwrap_or(most),
    })
}

/// Helpers have JS-supplied imports and no console entry point. No device
/// imports are automatically supplied, even when the names happen to match.
pub fn helper(bytes: &[u8]) -> Result<()> {
    ensure!(bytes.len() <= CODE_LIMIT && Parser::is_core_wasm(bytes), "expected a Wasm helper");
    let validated = Validator::new_with_features(features()).validate_all(bytes)?;
    let types = validated.as_ref();
    ensure!(types.memory_count() <= 1, "multiple helper memories");
    if types.memory_count() != 0 {
        let mem = types.memory_at(0);
        let limit = if mem.memory64 { MAX_PAGES64 } else { MAX_PAGES };
        ensure!(mem.initial <= limit && mem.maximum.unwrap_or(limit) <= limit, "helper memory too large");
    }
    Ok(())
}

pub struct Cart<B> {
    archive: archive::Archive<B>,
    pub manifest: Manifest,
    pub memory: Memory,
}
impl<B: AsRef<[u8]>> Cart<B> {
    pub fn open(bytes: B) -> Result<Self> {
        Self::open_with(bytes, |_, _| {})
    }
    /// `progress` hears the packed bytes verified so far and their total.
    pub fn open_with(bytes: B, progress: impl FnMut(usize, usize)) -> Result<Self> {
        let archive = archive::Archive::open_with(bytes, progress)?;
        let get = |name: &str| archive.file(name);
        let json = get(MANIFEST)?;
        let m: Manifest = serde_json::from_slice(&json).context("invalid manifest.json")?;
        m.check()?;
        let memory = if m.kind == Kind::Js {
            for path in std::iter::once(&m.entry).chain(&m.modules).chain(&m.workers).chain(&m.audio_worklets).chain(&m.physics_worklets) {
                ensure!(archive.len(path).context("missing script")? <= 64 << 20, "script too large");
                std::str::from_utf8(&get(path)?).with_context(|| format!("invalid UTF-8 script {path}"))?;
            }
            for path in &m.wasm_helpers {
                helper(&get(path)?).with_context(|| format!("invalid helper {path}"))?;
            }
            // Private, per-isolate scratch for device descriptors and Turbo transfers.
            Memory { wide:false, imported:true, shared:true, initial:256, maximum:MAX_PAGES }
        } else {
            let memory = program(&get(&m.entry)?).with_context(|| format!("invalid program {}", m.entry))?;
            ensure!(memory.wide == (m.kind == Kind::Wasm64), "manifest kind disagrees with Wasm memory width");
            if m.turbo {
                ensure!(memory.imported && memory.shared && memory.maximum == if memory.wide { MAX_PAGES64 } else { MAX_PAGES },
                    "Turbo requires a full-width shared env.memory (build with ZEUS_TURBO=1)");
            }
            memory
        };
        for name in &m.shaders {
            shader::header(&get(name)?).with_context(|| format!("invalid SPIR-V shader {name}"))?;
        }
        if let Some(list) = &m.pipelines {
            archive.len(list).with_context(|| format!("missing {list}"))?;
        }
        if let Some(cover) = &m.cover {
            let tex = m
                .textures
                .get(cover)
                .context("cover must be a declared KTX2 texture")?;
            ensure!(archive.len(cover).context("missing cover")? <= 8 << 20, "cover exceeds 8 MiB");
            let info = tex.info(&get(cover)?, 0)?;
            ensure!(
                matches!(tex.kind, texture::Kind::Rgb | texture::Kind::Rgba)
                    && info.layers == 1
                    && info.width <= 1024
                    && info.height <= 1024,
                "cover must be a single RGB or RGBA texture up to 1024 x 1024"
            );
        }
        // Executable resources are selected by manifest declarations.
        for name in archive.names() {
            ensure!(
                !name.ends_with(".wasm") || name == &m.entry || m.wasm_helpers.contains(name),
                "undeclared WebAssembly module {name}"
            );
            ensure!(
                !name.ends_with(".spv") || m.shaders.contains(name),
                "undeclared SPIR-V shader {name}"
            );
            ensure!(
                !name.ends_with(".ktx2") || m.textures.contains_key(name),
                "undeclared KTX2 asset {name}"
            );
        }
        for (name, texture) in &m.textures {
            ensure!(name.ends_with(".ktx2"), "expected .ktx2");
            texture.open(&get(name)?).with_context(|| format!("invalid texture {name}"))?;
        }
        Ok(Self { archive, manifest: m, memory })
    }
    pub fn file(&self, name: &str) -> Result<Arc<Vec<u8>>> {
        self.archive.file(name)
    }
    pub fn file_len(&self, name: &str) -> Option<usize> {
        self.archive.len(name)
    }
    pub fn read_range(&self, name: &str, from: usize, room: usize, sink: impl FnMut(&[u8]) -> Result<()>) -> Result<()> {
        self.archive.range(name, from, room, sink)
    }
}
#[cfg(feature = "tool")]
pub fn pack(root: &Path, output: &Path) -> Result<()> {
    pack_with_manifest(root, output).map(drop)
}

#[cfg(feature = "tool")]
pub fn pack_with_manifest(root: &Path, output: &Path) -> Result<Manifest> {
    pack_with_options(root, output, PackOptions::default())
}

#[cfg(feature = "tool")]
pub fn pack_with_options(root: &Path, output: &Path, options: PackOptions) -> Result<Manifest> {
    options.check()?;
    let root = root.canonicalize().with_context(|| format!("cannot open {}", root.display()))?;
    ensure!(root.is_dir(), "pack a directory containing manifest.json");
    let parent = output
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let dst = parent
        .canonicalize()
        .with_context(|| format!("no folder {} to write the cartridge in", parent.display()))?
        .join(output.file_name().context("missing output filename")?);
    ensure!(
        !dst.starts_with(&root),
        "put the output outside the cartridge directory"
    );
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    archive::pack(&root, temp.as_file_mut(), options)?;
    let manifest = validate(temp.path())?;
    // A temporary file is its owner's alone: a cartridge is for whoever
    // has the games folder.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        temp.as_file().set_permissions(std::fs::Permissions::from_mode(0o644))?;
    }
    temp.persist(&dst).with_context(|| format!("cannot write {}", dst.display()))?;
    Ok(manifest)
}
/// Everything the player checks, then each shader and model in full.
#[cfg(feature = "tool")]
pub fn validate(path: &Path) -> Result<Manifest> {
    let f = File::open(path).with_context(|| format!("cannot open {}", path.display()))?;
    // SAFETY: the packer checks its completed temporary file or a developer's local build.
    let cart = Cart::open(unsafe { memmap2::Mmap::map(&f)? })?;
    for name in &cart.manifest.shaders {
        shader::validate(&cart.file(name)?).with_context(|| format!("invalid SPIR-V shader {name}"))?;
    }
    for name in cart.archive.names() {
        if name.rsplit_once('.').is_some_and(|(_, ext)| {
            ext.eq_ignore_ascii_case("gltf") || ext.eq_ignore_ascii_case("glb")
        }) {
            cart.model(model::Input::Path(name), |_| true)
                .with_context(|| format!("invalid glTF model {name}"))?;
        }
    }
    Ok(cart.manifest)
}

#[cfg(all(test, feature = "tool"))]
mod tests {
    use super::*;
    #[test]
    fn program_contract() {
        let check = |body: &str| program(&wat::parse_str(format!(r#"(module {body} (func (export "main")))"#)).unwrap());
        assert!(check(r#"(import "env" "memory" (memory i64 1 10 shared))"#).is_ok());
        assert!(check(r#"(import "web.v2" "operation" (func (param i32 i32 i32 i32 i64 i64) (result i64))) (memory 1)"#).is_ok());
        for body in ["(memory 1)", r#"(import "env" "memory" (memory 1 10 shared))"#] {
            assert!(check(body).is_ok());
        }
        for body in [
            r#"(import "zeus" "link" (func)) (memory 1)"#,
            r#"(import "web" "online" (func)) (memory 1)"#,
            r#"(import "wasi_snapshot_preview1" "sock_accept" (func (result i32))) (memory 1)"#,
            r#"(import "wasi_snapshot_preview1" "nonexistent" (func (result i32))) (memory 1)"#,
            r#"(import "other" "memory" (memory 1 2 shared))"#,
            "(memory 1) (table i64 1 funcref)",
            "", "(memory i64 1)", "(memory i64 1)(memory 1)",
            r#"(import "env" "memory" (memory i64 1 2))"#,
            r#"(import "other" "memory" (memory i64 1 2 shared))"#,
            r#"(memory 1)(func (export "__web_frame") (param i32))"#,
            r#"(memory (export "__web_frame") 1)"#,
            r#"(import "web" "asset" (func (param i32 i32 i32 i32) (result i64))) (memory 1)"#,
            r#"(import "wasi" "thread-spawn" (func (param i32) (result i32))) (memory 1)"#,
            r#"(import "web" "log" (func (param i64 i64)))(memory 1)"#,
            r#"(import "wasi_snapshot_preview1" "fd_write" (func))(memory 1)"#,
        ] { assert!(check(body).is_err(), "{body}"); }
        assert!(program(&wat::parse_str(r#"(module (memory 1) (func (export "_start")))"#).unwrap()).is_err());
    }
    #[test]
    fn a_manifest_the_console_would_not_show_is_refused() {
        let manifest = |id: &str, title: &str| serde_json::from_value::<Manifest>(serde_json::json!({"version": 3, "id": id, "title": title, "entry": "main.wasm", "age": 0})).unwrap();
        manifest("game-1", "A Game").check().unwrap();
        // Text that turns around what is beside it, an id too long, and a rating there is not.
        assert!(manifest("game", "A \u{202e}emaG").check().is_err());
        assert!(manifest(&"a".repeat(129), "A Game").check().is_err());
        assert!(manifest("../game", "A Game").check().is_err());
        let mut adult = manifest("game", "A Game");
        adult.age = 19;
        assert!(adult.check().is_err());
    }
    #[test]
    fn manifest_buffering_takes_only_a_name() {
        let parse = |value: serde_json::Value| serde_json::from_value::<Manifest>(serde_json::json!({
            "version": 3, "id": "game", "entry": "main.wasm", "title": "Game", "age": 0, "buffering": value
        }));
        assert_eq!(parse("triple".into()).unwrap().buffering, Buffering::Triple);
        assert_eq!(parse("double".into()).unwrap().buffering, Buffering::Double);
        for invalid in ["mailbox".into(), "Double".into(), 2.into(), serde_json::Value::Null, serde_json::json!({"double": null})] {
            assert!(parse(invalid).is_err());
        }
    }
    #[test]
    fn paths() {
        for s in [
            "../x",
            "/x",
            "a//b",
            "C:/x",
            "foo\\bar",
            "a/%2e%2e/x",
            "a/..",
            "x.\n",
        ] {
            assert!(!valid_path(s));
        }
        assert!(valid_path("assets/世界.png"));
    }
    #[test]
    fn physics_imports_use_the_guest_pointer_width() {
        for (memory, ptr, wrong) in [("1 2 shared", "i32", "i64"), ("i64 1 2 shared", "i64", "i32")] {
            for name in ["rapier2d_call", "rapier3d_call"] {
                let module = |p| wat::parse_str(format!(r#"(module
                    (import "env" "memory" (memory {memory}))
                    (import "zeus" "{name}" (func (param i32 {p} i32) (result i64)))
                    (func (export "main")))"#)).unwrap();
                assert!(program(&module(ptr)).is_ok());
                assert!(program(&module(wrong)).is_err());
            }
        }
    }

    #[test]
    fn pointer_width_is_checked_on_both_sides_of_the_abi() {
        let code = |ptr, thread| wat::parse_str(format!(r#"(module
            (import "env" "memory" (memory i64 1 16 shared))
            (import "web" "log" (func (param {ptr} {ptr})))
            (import "wasi" "thread-spawn" (func (param i64) (result i32)))
            (func (export "wasi_thread_start") (param i32 {thread}))
            (func (export "main")))"#)).unwrap();
        assert!(program(&code("i64", "i64")).unwrap().wide);
        assert!(program(&code("i32", "i64")).is_err());
        assert!(program(&code("i64", "i32")).is_err());
        for body in ["(memory i64 1)", "(import \"env\" \"memory\" (memory i64 1 2))",
                     "(import \"env\" \"memory\" (memory i64 1 262145 shared))"] {
            let code = wat::parse_str(format!(r#"(module {body} (func (export "main")))"#)).unwrap();
            assert!(program(&code).is_err());
        }
    }

    #[test]
    fn declarations_and_helpers_are_checked_when_a_cartridge_opens() {
        let d = tempfile::tempdir().unwrap();
        let game = d.path().join("game");
        std::fs::create_dir(&game).unwrap();
        let dest = d.path().join("game.zcart");
        let build = |kind, entry, extra:serde_json::Value| {
            let mut m = serde_json::json!({"version":3, "id":"org.zeus.test",
                "title":"Test", "age":0, "entry":entry, "kind":kind});
            m.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            std::fs::write(game.join("manifest.json"), m.to_string()).unwrap();
            pack(&game, &dest)
        };
        let wasm = |name, src| std::fs::write(game.join(name), wat::parse_str(src).unwrap()).unwrap();
        wasm("main.wasm", r#"(module (memory 1) (func (export "main")))"#);
        assert!(build("wasm64", "main.wasm", serde_json::json!({})).is_err());
        assert!(build("wasm32", "main.wasm", serde_json::json!({"workers":["w.js"]})).is_err());
        std::fs::write(game.join("main.js"), "import './a.js';").unwrap();
        std::fs::write(game.join("a.js"), "").unwrap();
        wasm("helper.wasm", "(module (memory i64 1 2))");
        let declared = serde_json::json!({"modules":["a.js"], "wasmHelpers":["main.wasm","helper.wasm"]});
        build("js","main.js",declared.clone()).unwrap();
        for extra in [
            serde_json::json!({"workers":["absent.js"]}),
            serde_json::json!({"physicsWorklets":["absent.js"]}),
            serde_json::json!({"physicsWorklets":["a.js"]}),
            serde_json::json!({"modules":["../a.js"]}),
            serde_json::json!({"audioWorklets":["a.js"]}),
            serde_json::json!({"workers":["w.js"],"turbo":true}),
            serde_json::json!({"wasmHelpers":["main.wasm"]}),
        ] {
            let mut value = declared.clone();
            value.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            assert!(build("js","main.js",value).is_err());
        }
        std::fs::write(game.join("helper.wasm"), [0xff,0]).unwrap();
        assert!(build("js","main.js",declared).is_err());
    }
    #[test]
    fn cartridge_entry_points() {
        for (exports, missing) in [
            (r#"(func (export "_start"))"#, "main"),
            (r#"(func (export "main") (param f64))"#, "signature for export main"),
            (r#"(func (export "_initialize") (result i32) i32.const 0)"#, "signature for export _initialize"),
            (r#"(func (export "main"))(func (export "__web_frame") (param f32))"#, "signature for export __web_frame"),
        ] {
            let bytes = wat::parse_str(format!("(module (memory 1) {exports})")).unwrap();
            assert!(program(&bytes).unwrap_err().to_string().contains(missing));
        }
    }
    #[test]
    fn pack_roundtrip() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("src");
        std::fs::create_dir(&src).unwrap();
        let dest = d.path().join("test.zcart");
        let manifest = |shaders: &str| {
            std::fs::write(
                src.join("manifest.json"),
                format!(r#"{{"version":3,"id":"test","entry":"main.wasm","age":0,"title":"Test","shaders":[{shaders}]}}"#),
            )
            .unwrap()
        };
        manifest("");
        let wasm = |body: &str| wat::parse_str(format!("(module {body})")).unwrap();
        std::fs::write(src.join("main.wasm"), wasm(r#"(import "env" "memory" (memory 1 10 shared))(func (export "main"))"#)).unwrap();
        let file = src.join("manifest.json");
        std::fs::write(&file, std::fs::read_to_string(&file).unwrap().replace(r#""version":3"#, r#""version":2"#)).unwrap();
        assert!(pack(&src, &dest).unwrap_err().to_string().contains("version 3"));
        manifest("");
        pack(&src, &dest).unwrap();
        let original = validate(&dest).unwrap();
        assert_eq!(original.id, "test");
        assert!(!original.turbo);
        assert_eq!(original.buffering, Buffering::Triple);
        let mut json = serde_json::to_value(original).unwrap();
        assert!(json.get("buffering").is_none());
        json["buffering"] = "double".into();
        std::fs::write(&file, serde_json::to_vec(&json).unwrap()).unwrap();
        pack(&src, &dest).unwrap();
        let packed = validate(&dest).unwrap();
        assert_eq!(packed.buffering, Buffering::Double);
        assert_eq!(serde_json::to_value(packed).unwrap()["buffering"], "double");
        manifest("");
        std::fs::write(&file, std::fs::read_to_string(&file).unwrap().replace(r#""version":3"#, r#""version":3,"turbo":true"#)).unwrap();
        assert!(format!("{:#}", pack(&src, &dest).unwrap_err()).contains("Turbo requires"));
        std::fs::write(src.join("main.wasm"), wasm(r#"(import "env" "memory" (memory 1 65536 shared))(func (export "main"))"#)).unwrap();
        pack(&src, &dest).unwrap();
        assert!(validate(&dest).unwrap().turbo);
        manifest("");
        // Code the manifest does not name is refused.
        std::fs::write(src.join("helper.wasm"), wasm("(memory i64 1)")).unwrap();
        assert!(pack(&src, &dest).is_err());
        std::fs::remove_file(src.join("helper.wasm")).unwrap();
        std::fs::write(src.join("a.spv"), shader::tests::COMPUTE.map(u32::to_le_bytes).concat()).unwrap();
        assert!(pack(&src, &dest).is_err());
        manifest(r#""a.spv""#);
        pack(&src, &dest).unwrap();
        // A failed upgrade names the file and leaves the previous good cart intact.
        let mut old = shader::tests::COMPUTE;
        old[1] = 0x0001_0300;
        std::fs::write(src.join("a.spv"), old.map(u32::to_le_bytes).concat()).unwrap();
        let err = format!("{:#}", pack(&src, &dest).err().unwrap());
        assert!(err.contains("a.spv") && err.contains("SPIR-V 1.3") && err.contains("spv1.6"), "{err}");
        validate(&dest).unwrap();
        std::fs::write(src.join("a.spv"), shader::tests::COMPUTE.map(u32::to_le_bytes).concat()).unwrap();
        // A program with private memory and a frame callback works too.
        std::fs::write(src.join("main.wasm"), wasm(r#"(memory 1)(func (export "main"))(func (export "__web_frame") (param f64))"#)).unwrap();
        pack(&src, &dest).unwrap();
        validate(&dest).unwrap();
    }
}
