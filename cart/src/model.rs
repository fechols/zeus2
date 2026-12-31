//! The packer and the player read the same checked Zstd frames. Model URIs
//! are names inside this immutable archive, never OS paths.
use super::{Cart, valid_path};
use zeus_three::{MAX_BYTES, Model, Result, Source};

const MAX_WORKING_BYTES: usize = 1 << 30;

pub enum Input<'a> {
    Path(&'a str),
    Buffer(&'a [u8]),
}

#[derive(Debug)]
pub enum Error {
    Missing(String),
    Invalid(String),
    Quota,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(s) => f.write_str(s),
            Self::Missing(s) => write!(f, "missing model resource {s}"),
            Self::Quota => f.write_str("model exceeds memory budget"),
        }
    }
}
impl std::error::Error for Error {}

fn resolve(base: &str, uri: &str) -> Result<String> {
    let invalid = "invalid model resource URI";
    if uri.len() > 4096 {
        return Err(invalid.into());
    }
    let mut decoded = Vec::with_capacity(uri.len());
    let mut bytes = uri.bytes();
    while let Some(c) = bytes.next() {
        if c == b'%' {
            let mut hex = || bytes.next().and_then(|d| (d as char).to_digit(16)).ok_or(invalid);
            decoded.push((hex()? * 16 + hex()?) as u8);
        } else {
            decoded.push(c)
        }
    }
    let uri = std::str::from_utf8(&decoded).map_err(|_| invalid)?;
    let mut parts: Vec<_> = base.split('/').collect();
    parts.pop();
    for part in uri.split('/') {
        match part {
            "." => {}
            ".." => {
                parts.pop().ok_or("model resource outside cartridge")?;
            }
            _ if valid_path(part) => parts.push(part),
            _ => return Err(invalid.into()),
        }
    }
    let name = parts.join("/");
    valid_path(&name).then_some(name).ok_or(invalid.into())
}

struct Reader<'a, B, F> {
    cart: &'a Cart<B>,
    path: Option<&'a str>,
    remaining: usize,
    scratch: usize,
    take: F,
    failure: Option<Error>,
}
impl<B: AsRef<[u8]>, F: FnMut(usize) -> bool> Reader<'_, B, F> {
    fn file(&mut self, name: &str) -> Result<Vec<u8>> {
        let Some(len) = self.cart.file_len(name) else {
            self.failure = Some(Error::Missing(name.into()));
            return Err("missing file".into());
        };
        self.remaining = self
            .remaining
            .checked_sub(len)
            .ok_or("model and resources exceed 128 MiB")?;
        self.reserve(len)?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(len).map_err(|_| "cannot allocate model data")?;
        self.cart
            .read_range(name, 0, len, |chunk| {
                bytes.extend_from_slice(chunk);
                Ok(())
            })
            .map_err(|e| e.to_string())?;
        Ok(bytes)
    }
}
impl<B: AsRef<[u8]>, F: FnMut(usize) -> bool> Source for Reader<'_, B, F> {
    fn reserve(&mut self, bytes: usize) -> Result<()> {
        self.scratch = self
            .scratch
            .checked_sub(bytes)
            .ok_or("model requires excessive working memory")?;
        if !(self.take)(bytes) {
            self.failure = Some(Error::Quota);
            return Err("model allocation refused".into());
        }
        Ok(())
    }
    fn read(&mut self, uri: &str) -> Result<Vec<u8>> {
        let base = self.path.ok_or("buffer models must be self-contained")?;
        self.file(&resolve(base, uri)?)
    }
}

impl<B: AsRef<[u8]>> Cart<B> {
    pub fn texture(
        &self,
        path: &str,
        srgb: bool,
        take: impl FnMut(usize) -> bool,
    ) -> std::result::Result<zeus_three::Image, Error> {
        if !valid_path(path) {
            return Err(Error::Invalid("invalid texture path".into()));
        }
        let mut reader = Reader {
            cart: self,
            path: None,
            remaining: MAX_BYTES,
            scratch: MAX_WORKING_BYTES,
            take,
            failure: None,
        };
        reader
            .file(path)
            .and_then(|bytes| zeus_three::texture(&bytes, &mut reader, srgb))
            .map_err(|msg| reader.failure.unwrap_or(Error::Invalid(msg)))
    }

    /// Keep the scratch reservations made by take alive until upload finishes.
    pub fn model(&self, input: Input<'_>, take: impl FnMut(usize) -> bool) -> std::result::Result<Model, Error> {
        let mut reader = Reader {
            cart: self,
            path: None,
            remaining: MAX_BYTES,
            scratch: MAX_WORKING_BYTES,
            take,
            failure: None,
        };
        let result = match input {
            Input::Path(path) if valid_path(path) => {
                reader.path = Some(path);
                reader
                    .file(path)
                    .and_then(|bytes| zeus_three::load(&bytes, &mut reader))
            }
            Input::Path(_) => Err("invalid model path".into()),
            Input::Buffer(bytes) => zeus_three::load(bytes, &mut reader),
        };
        result.map_err(|msg| reader.failure.unwrap_or(Error::Invalid(msg)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cartridge_relative_uris() {
        let path = "art/models/a.gltf";
        assert_eq!(resolve(path, "../maps/a%20b.png").unwrap(), "art/maps/a b.png");
        assert_eq!(resolve(path, "./geometry.bin").unwrap(), "art/models/geometry.bin");
        for uri in [
            "../../../f",
            "../../%2e%2e/f",
            "file:/x",
            "//host/file",
            "https://host",
            "/absolute",
            "C:\\x",
            "%5c",
            "a?x",
            "bad%",
            "a#b",
        ] {
            assert!(resolve(path, uri).is_err(), "{uri}");
        }
    }
}
