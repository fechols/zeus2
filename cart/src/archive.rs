//! A v3 cartridge is a sequence of ordinary, independently checked Zstd frames.
//! Directory: magic, LE u32 JSON length, then [[path, decoded length], ...].
//! Directory and each file start a new frame and split at 1 MiB boundaries.
use crate::{
    MANIFEST, valid_path,
    zstd::{self, CHUNK},
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{HashMap, VecDeque},
    ops::Range,
    sync::{Arc, Mutex},
};

pub const CART_LIMIT: u64 = 8 << 30;
const MAGIC: &[u8; 8] = b"ZCART3\r\n";
const DIRECTORY: usize = 80 << 20;
const FILES: usize = 65536;
const CACHE: usize = 16 << 20;

type Directory = Vec<(String, u64)>;
struct Entry {
    size: usize,
    frames: Vec<Range<usize>>,
    resident: Option<Arc<Vec<u8>>>,
}
pub(super) struct Archive<B> {
    bytes: B,
    files: HashMap<String, Entry>,
    // Recently requested blocks of nonresident files, by position in the snapshot.
    recent: Mutex<VecDeque<(usize, Arc<Vec<u8>>)>>,
}

fn directory(input: &mut &[u8], d: &mut zstd::Decoder) -> Result<Directory> {
    let mut body = d
        .frame(input, CHUNK)
        .context("expected a checked v3 .zcart directory")?;
    ensure!(
        body.len() >= 12 && body.starts_with(MAGIC),
        "expected .zcart v3"
    );
    let n = u32::from_le_bytes(body[8..12].try_into()?) as usize;
    ensure!(n <= DIRECTORY, "cartridge directory too large");
    while body.len() < n + 12 {
        ensure!(body.len().is_multiple_of(CHUNK), "short directory frame");
        let next = d.frame(input, CHUNK)?;
        ensure!(!next.is_empty(), "empty directory frame");
        body.extend(next);
    }
    ensure!(body.len() == n + 12, "invalid directory size");
    // Bound the count during parsing. Even an 80 MiB JSON document can
    // describe millions of tiny entries if it comes from a hostile source.
    struct Entries;
    impl<'de> serde::de::Visitor<'de> for Entries {
        type Value = Directory;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a list of cartridge files")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(
            self,
            mut seq: A,
        ) -> Result<Directory, A::Error> {
            let mut files = Directory::new();
            while let Some(file) = seq.next_element()? {
                if files.len() == FILES {
                    return Err(serde::de::Error::custom("too many cartridge files"));
                }
                files.push(file);
            }
            Ok(files)
        }
    }
    let mut json = serde_json::Deserializer::from_slice(&body[12..]);
    let files = serde::Deserializer::deserialize_seq(&mut json, Entries)
        .context("invalid cartridge directory")?;
    json.end()?;
    ensure!(
        files.first().is_some_and(|(s, _)| s == MANIFEST),
        "expected manifest.json first"
    );
    Ok(files)
}

impl<B: AsRef<[u8]>> Archive<B> {
    #[cfg(test)]
    pub fn open(bytes: B) -> Result<Self> {
        Self::open_with(bytes, |_, _| {})
    }
    /// `progress` hears the packed bytes verified so far and their total.
    pub fn open_with(bytes: B, mut progress: impl FnMut(usize, usize)) -> Result<Self> {
        let data = bytes.as_ref();
        ensure!(data.len() as u64 <= CART_LIMIT, "cartridge exceeds 8 GiB");
        let mut input = data;
        let mut decoder = zstd::Decoder::default();
        let mut files = HashMap::new();
        let mut budget = CART_LIMIT;
        let mut cache = CACHE;
        for (name, size) in directory(&mut input, &mut decoder)? {
            ensure!(
                valid_path(&name) && !files.contains_key(&name),
                "invalid or duplicate member {name}"
            );
            budget = budget
                .checked_sub(size)
                .context("decoded cartridge exceeds 8 GiB")?;
            let size = usize::try_from(size)?;
            ensure!(name != MANIFEST || size <= 65536, "manifest exceeds 64 KiB");
            let mut resident = (size <= cache).then(Vec::new);
            let mut frames = Vec::new();
            let mut remaining = size;
            loop {
                let start = data.len() - input.len();
                let expected = CHUNK.min(remaining);
                let chunk = decoder
                    .frame(&mut input, expected)
                    .with_context(|| format!("{name} frame {}", frames.len()))?;
                ensure!(chunk.len() == expected, "incorrect decoded size for {name}");
                frames.push(start..data.len() - input.len());
                progress(data.len() - input.len(), data.len());
                if let Some(all) = &mut resident {
                    all.extend_from_slice(&chunk);
                    cache -= chunk.len();
                }
                remaining -= expected;
                if remaining == 0 {
                    break;
                }
            }
            files.insert(
                name,
                Entry {
                    size,
                    frames,
                    resident: resident.map(Arc::new),
                },
            );
        }
        ensure!(input.is_empty(), "trailing cartridge data");
        Ok(Self {
            bytes,
            files,
            recent: Mutex::default(),
        })
    }

    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.files.keys()
    }
    pub fn len(&self, name: &str) -> Option<usize> {
        self.files.get(name).map(|e| e.size)
    }

    /// The sink never sees a partial, unverified frame. A range fetch touches
    /// only the blocks it spans, regardless of the file's logical size.
    pub fn range(
        &self,
        name: &str,
        from: usize,
        room: usize,
        mut sink: impl FnMut(&[u8]) -> Result<()>,
    ) -> Result<()> {
        let entry = self
            .files
            .get(name)
            .with_context(|| format!("missing asset {name}"))?;
        let end = from.saturating_add(room).min(entry.size);
        if from >= end {
            return Ok(());
        }
        if let Some(plain) = &entry.resident {
            return sink(&plain[from..end]);
        }
        let mut decoder = zstd::Decoder::default();
        for i in from / CHUNK..end.div_ceil(CHUNK) {
            let frame = &entry.frames[i];
            let mut recent = self.recent.lock().unwrap();
            let bytes = if let Some((_, b)) = recent.iter().find(|(key, _)| *key == frame.start) {
                b.clone()
            } else {
                let mut input = &self.bytes.as_ref()[frame.clone()];
                let b = Arc::new(
                    decoder
                        .frame(&mut input, CHUNK)
                        .with_context(|| format!("{name} frame {i}"))?,
                );
                ensure!(
                    input.is_empty() && b.len() == (entry.size - i * CHUNK).min(CHUNK),
                    "changed frame in {name}"
                );
                if recent.len() == 4 {
                    recent.pop_front();
                }
                recent.push_back((frame.start, b.clone()));
                b
            };
            drop(recent);
            sink(&bytes[from.saturating_sub(i * CHUNK)..(end - i * CHUNK).min(bytes.len())])?;
        }
        Ok(())
    }

    pub fn file(&self, name: &str) -> Result<Arc<Vec<u8>>> {
        let entry = self
            .files
            .get(name)
            .with_context(|| format!("missing asset {name}"))?;
        if let Some(plain) = &entry.resident {
            return Ok(plain.clone());
        }
        // Large arbitrary files are served via range(), never materialized by fetch.
        ensure!(
            entry.size <= crate::CODE_LIMIT,
            "asset too large to load as one buffer: {name}"
        );
        let mut out = Vec::new();
        out.try_reserve_exact(entry.size)?;
        self.range(name, 0, entry.size, |part| {
            out.extend_from_slice(part);
            Ok(())
        })?;
        Ok(Arc::new(out))
    }
}

#[cfg(feature = "tool")]
pub fn pack(
    root: &std::path::Path,
    out: &mut std::fs::File,
    options: crate::PackOptions,
) -> Result<()> {
    let mut files = Directory::new();
    let mut budget = CART_LIMIT;
    for entry in walkdir::WalkDir::new(root).sort_by_file_name() {
        let entry = entry?;
        if entry.file_type().is_dir() {
            continue;
        }
        // What a file manager leaves in a folder is no part of the game.
        if matches!(entry.file_name().to_str(), Some(".DS_Store" | "Thumbs.db" | "desktop.ini")) {
            continue;
        }
        ensure!(
            entry.file_type().is_file(),
            "expected a regular file at {}",
            entry.path().display()
        );
        let name = entry
            .path()
            .strip_prefix(root)?
            .to_str()
            .context("expected UTF-8")?
            .replace(std::path::MAIN_SEPARATOR, "/");
        ensure!(
            valid_path(&name) && files.len() < FILES,
            "invalid path or too many files: {name}"
        );
        let size = if name.ends_with(".ktx2") {
            crate::ktx::packed_size(entry.path())
                .with_context(|| format!("invalid texture {name}"))?
        } else {
            entry.metadata()?.len()
        };
        budget = budget
            .checked_sub(size)
            .context("decoded cartridge exceeds 8 GiB")?;
        files.push((name, size));
    }
    files.sort_by_key(|(p, _)| (p != MANIFEST, !p.ends_with(".wasm"), !p.ends_with(".spv")));
    let mut dir = MAGIC.to_vec();
    dir.extend([0; 4]);
    serde_json::to_writer(&mut dir, &files)?;
    let n = dir.len() - 12;
    ensure!(n <= DIRECTORY, "cartridge directory too large");
    dir[8..12].copy_from_slice(&(n as u32).to_le_bytes());
    options.write(root, out, dir, &files)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(lengths: &[(&str, u64)]) -> Vec<u8> {
        let mut directory = MAGIC.to_vec();
        let json = serde_json::to_vec(lengths).unwrap();
        directory.extend((json.len() as u32).to_le_bytes());
        directory.extend(json);
        zstd::encode(&directory)
    }

    #[cfg(feature = "tool")]
    #[test]
    fn parallel_pack_preserves_checked_frames_in_directory_order() -> Result<()> {
        use crate::PackOptions;
        use std::fs;

        let root = tempfile::tempdir()?;
        let path = root.path();
        fs::write(path.join(MANIFEST), b"{}")?;
        fs::write(path.join("empty"), [])?;
        let mut large = vec![1; CHUNK * 3 + 5];
        for (i, part) in large.chunks_mut(CHUNK).enumerate() {
            part.fill(i as u8);
        }
        fs::write(path.join("large"), &large)?;
        for i in 0..32u8 {
            fs::write(path.join(format!("small-{i:02}")), [i])?;
        }
        let encode = |jobs, level| -> Result<Vec<u8>> {
            let mut temp = tempfile::NamedTempFile::new()?;
            pack(path, temp.as_file_mut(), PackOptions { jobs, level })?;
            Ok(fs::read(temp.path())?)
        };
        for level in [1, 7, 22] {
            let data = encode(4, level)?;
            assert!(data == encode(1, level)?, "worker count changed level {level} output");
            let cart = Archive::open(&data)?;
            assert_eq!(cart.files["empty"].frames.len(), 1);
            assert!(cart.file("empty")?.is_empty());
            assert_eq!(cart.files["large"].frames.len(), 4);
            assert!(cart.file("large")?.as_slice() == large);
            for i in 0..32u8 {
                assert_eq!(cart.file(&format!("small-{i:02}"))?.as_slice(), [i]);
            }
            let mut bad = data;
            *bad.last_mut().unwrap() ^= 1;
            assert!(Archive::open(&bad).is_err());
        }
        Ok(())
    }

    #[cfg(feature = "tool")]
    #[test]
    fn model_files_use_checked_zstd_across_chunk_boundaries() -> Result<()> {
        let root = tempfile::tempdir()?;
        std::fs::write(root.path().join(MANIFEST), b"{}")?;
        // Exercise the archive layer independently of glTF validation.
        let bytes = vec![b' '; CHUNK + 4096];
        for name in ["scene.gltf", "scene.glb"] {
            std::fs::write(root.path().join(name), &bytes)?;
        }
        let mut packed = tempfile::NamedTempFile::new()?;
        pack(root.path(), packed.as_file_mut(), crate::PackOptions::default())?;
        let data = std::fs::read(packed.path())?;
        let archive = Archive::open(&data)?;
        for name in ["scene.gltf", "scene.glb"] {
            let frames = &archive.files[name].frames;
            assert_eq!(frames.len(), 2);
            for (range, raw) in frames.iter().zip(bytes.chunks(CHUNK)) {
                let frame = &data[range.clone()];
                assert_eq!(frame[..4], [0x28, 0xb5, 0x2f, 0xfd]);
                assert_ne!(frame[4] & 4, 0, "missing Zstd checksum");
                assert!(frame.len() < raw.len());
            }
            assert_eq!(archive.file(name)?.as_slice(), bytes);
        }
        Ok(())
    }

    #[test]
    fn checks_directory_and_every_file_even_when_unused() {
        let frames = [
            header(&[(MANIFEST, 2), ("empty", 0), ("unused", 3)]),
            zstd::encode(b"{}"),
            zstd::encode(b""),
            zstd::encode(b"abc"),
        ];
        let bytes = frames.concat();
        let archive = Archive::open(&bytes).unwrap();
        assert_eq!(archive.len("empty"), Some(0));
        // Verification is heard a frame at a time, to the last packed byte.
        let mut heard = vec![];
        Archive::open_with(&bytes, |done, total| heard.push((done, total))).unwrap();
        assert!(heard.is_sorted() && heard.len() == 3 && heard.last() == Some(&(bytes.len(), bytes.len())));
        let mut start = 0;
        for part in &frames {
            for at in [start + 4, start + part.len() - 1] {
                let mut bad = bytes.clone();
                bad[at] ^= if at == start + 4 { 4 } else { 1 };
                assert!(Archive::open(bad).is_err());
            }
            start += part.len();
        }
        assert!(Archive::open(&bytes[..bytes.len() - 1]).is_err());
        assert!(Archive::open([bytes, zstd::encode(b"")].concat()).is_err());
        for dir in [
            vec![(MANIFEST, 1)],
            vec![(MANIFEST, 2), (MANIFEST, 0)],
            vec![(MANIFEST, 2), ("../bad", 0)],
        ] {
            let data = [header(&dir), frames[1].clone(), frames[2].clone()].concat();
            assert!(Archive::open(data).is_err());
        }
    }

    #[test]
    fn range_access_across_nonresident_frames() -> Result<()> {
        let len = CACHE + 3;
        let mut bytes = header(&[(MANIFEST, 2), ("large", len as u64)]);
        bytes.extend(zstd::encode(b"{}"));
        let block = zstd::encode(&vec![7; CHUNK]);
        for _ in 0..CACHE / CHUNK {
            bytes.extend_from_slice(&block);
        }
        bytes.extend(zstd::encode(&[8, 9, 10]));
        let archive = Archive::open(bytes)?;
        assert!(archive.files["large"].resident.is_none());
        for _ in 0..2 {
            let mut out = vec![];
            archive.range("large", CACHE - 2, usize::MAX, |part| {
                out.extend_from_slice(part);
                Ok(())
            })?;
            assert_eq!(out, [7, 7, 8, 9, 10]);
            archive.range("large", len, 1, |_| panic!("past end"))?;
            assert_eq!(archive.recent.lock().unwrap().len(), 2);
        }
        Ok(())
    }
}
