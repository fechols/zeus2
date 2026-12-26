//! A cart is a stored ZIP64 archive. All reads are slices into one immutable snapshot.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    io::{self, Cursor},
    ops::Range,
};
#[cfg(feature = "tool")]
use std::{fs::File, path::Path};
use wasmparser::{Parser, Payload, TypeRef, Validator};
use zip::{CompressionMethod, ZipArchive};

pub mod shader;
pub mod texture;
const MANIFEST: &str = "manifest.json";
const CODE_LIMIT: usize = 1 << 30;
const MAX_PAGES: u64 = 65536;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub version: u32,
    pub id: String,
    /// The one WebAssembly module. Threads and worklets are further instances of it.
    pub entry: String,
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
    pub imported: bool,
    pub shared: bool,
    pub initial: u64,
    pub maximum: u64,
}

/// The WebAssembly features a program may use: the console's compiler's own
/// list (`zap::features`, which a test of the runtime's holds this to), so
/// that what the packer takes the console runs.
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
}

/// Check the actual memory index type, including compact imports. Never infer it
/// from a filename, a custom section or the width of a table.
pub fn program(bytes: &[u8]) -> Result<Memory> {
    ensure!(bytes.len() <= CODE_LIMIT, "module exceeds 1 GiB");
    ensure!(
        Parser::is_core_wasm(bytes),
        "expected a core WebAssembly module"
    );
    Validator::new_with_features(features()).validate_all(bytes)?;
    let mut memories = Vec::new();
    for part in Parser::new(0).parse_all(bytes) {
        match part? {
            Payload::ImportSection(section) => {
                for import in section.into_imports() {
                    if let TypeRef::Memory(m) = import?.ty {
                        memories.push((true, m));
                    }
                }
            }
            Payload::MemorySection(section) => {
                for m in section {
                    memories.push((false, m?));
                }
            }
            _ => (),
        }
    }
    ensure!(memories.len() == 1, "expected exactly one memory");
    let (imported, m) = memories[0];
    let most = MAX_PAGES;
    ensure!(
        m.initial <= most
            && m.maximum.unwrap_or(most) <= most
            && m.page_size_log2.is_none(),
        "memory exceeds the address space"
    );
    Ok(Memory {
        imported,
        shared: m.shared,
        initial: m.initial,
        maximum: m.maximum.unwrap_or(most),
    })
}

pub struct Cart<B> {
    bytes: B,
    pub manifest: Manifest,
    files: HashMap<String, Range<usize>>,
}
impl<B: AsRef<[u8]>> Cart<B> {
    pub fn open(bytes: B) -> Result<Self> {
        let data = bytes.as_ref();
        ensure!(
            data.starts_with(b"PK\x03\x04"),
            "unsupported .zcart (legacy games must be rebuilt)"
        );
        let mut zip = ZipArchive::new(Cursor::new(data))?;
        ensure!(
            zip.len() <= 65536 && zip.offset() == 0 && !zip.has_overlapping_files()?,
            "invalid archive layout"
        );
        let mut files = HashMap::new();
        for i in 0..zip.len() {
            let file = zip.by_index(i)?;
            let name = std::str::from_utf8(file.name_raw())?;
            ensure!(
                valid_path(name)
                    && file.is_file()
                    && !file.is_symlink()
                    && !file.encrypted()
                    && file.compression() == CompressionMethod::Stored
                    && file.size() == file.compressed_size(),
                "invalid member {name}"
            );
            let start = usize::try_from(file.data_start().context("missing data offset")?)?;
            let end = start
                .checked_add(usize::try_from(file.size())?)
                .context("entry overflow")?;
            ensure!(
                end <= data.len() && files.insert(name.to_owned(), start..end).is_none(),
                "invalid entry {name}"
            );
        }
        let get = |name: &str| -> Result<&[u8]> {
            Ok(&data[files
                .get(name)
                .with_context(|| format!("missing {name}"))?
                .clone()])
        };
        let json = get(MANIFEST)?;
        ensure!(json.len() <= 65536, "manifest exceeds 64 KiB");
        let m: Manifest = serde_json::from_slice(json).context("invalid manifest.json")?;
        ensure!(
            m.version == 2
                && m.age <= 18
                && !m.id.is_empty()
                && m.id.len() <= 128
                && m.id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
                && !m.title.trim().is_empty(),
            "invalid version, id, title or age"
        );
        ensure!(m.entry.ends_with(".wasm"), "expected a .wasm entry");
        program(get(&m.entry)?)?;
        imports(get(&m.entry)?)?;
        ensure!(
            exports(get(&m.entry)?)?.iter().any(|e| matches!(*e, "_start" | "main")),
            "cart must export main or _start"
        );
        for name in &m.shaders {
            shader::header(get(name)?).with_context(|| format!("invalid SPIR-V shader {name}"))?;
        }
        if let Some(list) = &m.pipelines {
            get(list)?;
        }
        if let Some(cover) = &m.cover {
            let tex = m
                .textures
                .get(cover)
                .context("cover must be a declared KTX2 texture")?;
            let bytes = get(cover)?;
            ensure!(bytes.len() <= 8 << 20, "cover exceeds 8 MiB");
            let info = tex.info(bytes, 0)?;
            ensure!(
                matches!(tex.kind, texture::Kind::Rgb | texture::Kind::Rgba)
                    && info.layers == 1
                    && info.width <= 1024
                    && info.height <= 1024,
                "cover must be a single RGB or RGBA texture up to 1024 x 1024"
            );
        }
        // Only compiled code runs, and all of it is declared.
        for name in files.keys() {
            ensure!(
                !name.ends_with(".wasm") || name == &m.entry,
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
            texture.open(get(name)?)?;
        }
        Ok(Self {
            bytes,
            files,
            manifest: m,
        })
    }
    pub fn file(&self, name: &str) -> Result<&[u8]> {
        Ok(&self.bytes.as_ref()[self
            .files
            .get(name)
            .with_context(|| format!("missing asset {name}"))?
            .clone()])
    }
    pub fn verify(&self) -> Result<()> {
        let mut zip = ZipArchive::new(Cursor::new(self.bytes.as_ref()))?;
        for i in 0..zip.len() {
            io::copy(&mut zip.by_index(i)?, &mut io::sink())?;
        }
        Ok(())
    }
}
/// Every function the console gives a program to import, but for WASI
/// preview 1's, each of which it answers (the table of `runtime/src/web.rs`,
/// which a test of the runtime's holds this to).
pub const IMPORTS: &[(&str, &str)] = &[
    ("web", "now"), ("web", "log"), ("web", "close"), ("web", "hidden"), ("web", "language"), ("web", "inner"),
    ("web", "asset"), ("web", "fonts"), ("web", "font"), ("web", "estimate"), ("web", "key_label"),
    ("web", "compression"), ("web", "file_read"), ("web", "file_write"), ("web", "file_remove"),
    ("web", "file_mkdir"), ("web", "file_list"), ("web", "gamepads"), ("web", "event"), ("web", "effect"),
    ("web", "pointer_lock"), ("web", "keyboard"), ("web", "sensor"), ("web", "sensor_read"), ("web", "wgpu"), ("web", "audio"),
    ("zeus", "wait"), ("zeus", "wake"), ("zeus", "cpu_free"),
    ("wasi", "thread-spawn"),
];
/// A program that imports a function the console does not have could not
/// start: it is refused here, by the function's name.
fn imports(bytes: &[u8]) -> Result<()> {
    for part in Parser::new(0).parse_all(bytes) {
        if let Payload::ImportSection(section) = part? {
            for import in section.into_imports() {
                let i = import?;
                ensure!(
                    !matches!(i.ty, TypeRef::Func(_))
                        || (i.module == "wasi_snapshot_preview1" && !i.name.starts_with("sock_"))
                        || IMPORTS.contains(&(i.module, i.name)),
                    "the program imports {}.{}, a function the console does not have",
                    i.module,
                    i.name
                );
            }
        }
    }
    Ok(())
}
fn exports(bytes: &[u8]) -> Result<Vec<&str>> {
    let mut names = Vec::new();
    for part in Parser::new(0).parse_all(bytes) {
        if let Payload::ExportSection(section) = part? {
            for export in section {
                let e = export?;
                if e.kind == wasmparser::ExternalKind::Func {
                    names.push(e.name)
                }
            }
        }
    }
    Ok(names)
}

#[cfg(feature = "tool")]
pub fn pack(root: &Path, output: &Path) -> Result<()> {
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};
    let root = root.canonicalize()?;
    ensure!(root.is_dir(), "pack a directory containing manifest.json");
    let parent = output
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let dst = parent
        .canonicalize()?
        .join(output.file_name().context("missing output filename")?);
    ensure!(
        !dst.starts_with(&root),
        "put the output outside the cartridge directory"
    );
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    let mut writer = ZipWriter::new(&mut temp);
    for entry in walkdir::WalkDir::new(&root).sort_by_file_name() {
        let entry = entry?;
        if entry.file_type().is_dir() {
            continue;
        }
        ensure!(
            entry.file_type().is_file(),
            "expected a regular file at {}",
            entry.path().display()
        );
        let path = entry
            .path()
            .strip_prefix(&root)?
            .to_str()
            .context("expected UTF-8")?
            .replace(std::path::MAIN_SEPARATOR, "/");
        ensure!(valid_path(&path), "invalid cartridge path {path}");
        let mut src = File::open(entry.path())?;
        writer.start_file(
            path,
            SimpleFileOptions::default()
                .compression_method(CompressionMethod::Stored)
                .large_file(src.metadata()?.len() >= u32::MAX as u64),
        )?;
        io::copy(&mut src, &mut writer)?;
    }
    writer.finish()?.flush()?;
    validate(temp.path())?;
    temp.persist(dst)?;
    Ok(())
}
/// Everything the player checks, then each shader in full.
#[cfg(feature = "tool")]
pub fn validate(path: &Path) -> Result<Manifest> {
    let f = File::open(path)?;
    // SAFETY: the packer checks its completed temporary file or a developer's local build.
    let cart = Cart::open(unsafe { memmap2::Mmap::map(&f)? })?;
    cart.verify()?;
    for name in &cart.manifest.shaders {
        shader::parse(cart.file(name)?).with_context(|| format!("invalid SPIR-V shader {name}"))?;
    }
    Ok(cart.manifest)
}

#[cfg(all(test, feature = "tool"))]
mod tests {
    use super::*;
    #[test]
    fn memory_width() {
        for body in [
            "(memory i64 1)",
            "(memory 1) (table i64 1 funcref)",
            "(import \"env\" \"memory\" (memory i64 1 10 shared))",
        ] {
            assert!(program(&wat::parse_str(format!("(module {body})")).unwrap()).is_err());
        }
        for body in ["(memory 1)", "(import \"env\" \"memory\" (memory 1 10 shared))"] {
            assert!(program(&wat::parse_str(format!("(module {body})")).unwrap()).is_ok());
        }
        for body in ["", "(memory i64 1)(memory 1)"] {
            assert!(program(&wat::parse_str(format!("(module {body})")).unwrap()).is_err());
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
    fn pack_roundtrip() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("src");
        std::fs::create_dir(&src).unwrap();
        let dest = d.path().join("test.zcart");
        let manifest = |shaders: &str| {
            std::fs::write(
                src.join("manifest.json"),
                format!(r#"{{"version":2,"id":"test","entry":"main.wasm","age":0,"title":"Test","shaders":[{shaders}]}}"#),
            )
            .unwrap()
        };
        manifest("");
        let wasm = |body: &str| wat::parse_str(format!("(module {body})")).unwrap();
        std::fs::write(src.join("main.wasm"), wasm(r#"(memory 1)(func (export "main"))"#)).unwrap();
        pack(&src, &dest).unwrap();
        assert_eq!(validate(&dest).unwrap().id, "test");
        // Code the manifest does not name is refused.
        std::fs::write(src.join("helper.wasm"), wasm("(memory 1)")).unwrap();
        assert!(pack(&src, &dest).is_err());
        std::fs::remove_file(src.join("helper.wasm")).unwrap();
        std::fs::write(src.join("a.spv"), shader::tests::COMPUTE.map(u32::to_le_bytes).concat()).unwrap();
        assert!(pack(&src, &dest).is_err());
        manifest(r#""a.spv""#);
        pack(&src, &dest).unwrap();
        for import in [
            r#"(import "zeus" "link" (func))"#,
            r#"(import "web" "online" (func))"#,
            r#"(import "wasi_snapshot_preview1" "sock_send" (func))"#,
        ] {
            let body = format!(r#"{import} (memory 1) (func (export "main"))"#);
            std::fs::write(src.join("main.wasm"), wasm(&body)).unwrap();
            assert!(pack(&src, &dest).is_err());
        }
        std::fs::write(src.join("main.wasm"), wasm(r#"(memory i64 1)(func (export "main"))"#)).unwrap();
        assert!(pack(&src, &dest).is_err());
        validate(&dest).unwrap();
    }
}
