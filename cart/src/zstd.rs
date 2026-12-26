//! Zeus' checked Zstandard profile. A frame is the smallest unit we publish.
use ruzstd::{
    decoding::FrameDecoder,
    encoding::{CompressionLevel, compress_to_vec},
};
use std::{fmt, io::Write};

pub const CHUNK: usize = 1 << 20;
pub const MAX_FRAME: usize = 8 << 20;
const MAGIC: [u8; 4] = [0x28, 0xb5, 0x2f, 0xfd];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Format,
    TooLarge,
    Missing,
    Mismatch,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Format => "invalid or truncated Zstd frame",
            Self::TooLarge => "Zstd frame exceeds its limit",
            Self::Missing => "missing Zstd checksum",
            Self::Mismatch => "Zstd checksum mismatch",
        })
    }
}
impl std::error::Error for Error {}

/// With ruzstd's hash feature the encoder sets the flag and writes XXH64's low word.
pub fn encode(data: &[u8]) -> Vec<u8> {
    assert!(data.len() <= CHUNK);
    compress_to_vec(data, CompressionLevel::Fastest)
}
pub fn write(mut out: impl Write, bytes: &[u8]) -> std::io::Result<()> {
    if bytes.is_empty() {
        return out.write_all(&encode(&[]));
    }
    for part in bytes.chunks(CHUNK) {
        out.write_all(&encode(part))?;
    }
    Ok(())
}

#[derive(Default)]
enum Stage {
    #[default]
    Header,
    Block,
    Trailer,
}

pub struct Decoder {
    decoder: FrameDecoder,
    stage: Stage,
    expected: Option<u64>,
    pending: Vec<u8>,
}
impl Default for Decoder {
    fn default() -> Self {
        let mut decoder = FrameDecoder::new();
        decoder.set_max_window_size(MAX_FRAME as u64);
        Self {
            decoder,
            stage: Stage::Header,
            expected: None,
            pending: Vec::new(),
        }
    }
}

pub enum Step {
    NeedInput,
    Progress(usize),
    Verified(usize, Vec<u8>),
}
impl Decoder {
    pub fn between_frames(&self) -> bool {
        matches!(self.stage, Stage::Header)
    }
    pub fn incomplete(&self) -> Error {
        if matches!(self.stage, Stage::Trailer) {
            Error::Missing
        } else {
            Error::Format
        }
    }

    /// Consume at most one header, block or trailer. The caller keeps incomplete input.
    pub fn step(&mut self, input: &[u8], limit: usize) -> Result<Step, Error> {
        use Error::*;
        let limit = limit.min(MAX_FRAME);
        let (n, last) = match self.stage {
            Stage::Header => {
                if input.len() < 4 {
                    return Ok(Step::NeedInput);
                }
                // Zstd skippable frames have no way to carry a content checksum.
                if matches!(input[..4], [0x50..=0x5f, 0x2a, 0x4d, 0x18]) {
                    return Err(Missing);
                }
                if input[..4] != MAGIC {
                    return Err(Format);
                }
                let Some(&flags) = input.get(4) else {
                    return Ok(Step::NeedInput);
                };
                if flags & 8 != 0 {
                    return Err(Format);
                }
                if flags & 4 == 0 {
                    return Err(Missing);
                }
                let mut rest = input;
                if self.decoder.reset(&mut rest).is_err() {
                    return if input.len() < 18 {
                        Ok(Step::NeedInput)
                    } else {
                        Err(Format)
                    };
                }
                self.expected = (flags & 0xe0 != 0).then(|| self.decoder.content_size());
                if self.expected.is_some_and(|n| n > limit as u64) {
                    return Err(TooLarge);
                }
                self.stage = Stage::Block;
                return Ok(Step::Progress(input.len() - rest.len()));
            }
            Stage::Block => {
                if input.len() < 3 {
                    return Ok(Step::NeedInput);
                }
                let head = u32::from_le_bytes([input[0], input[1], input[2], 0]);
                let size = (head >> 3) as usize;
                if size > 128 << 10 || head & 6 == 6 {
                    return Err(Format);
                }
                (3 + if head & 6 == 2 { 1 } else { size }, head & 1 != 0)
            }
            Stage::Trailer => (4, false),
        };
        let Some(part) = input.get(..n) else {
            return Ok(Step::NeedInput);
        };
        let d = &mut self.decoder;
        if d.decode_from_to(part, &mut []).map_err(|_| Format)?.0 != n {
            return Err(Format);
        }
        if self.pending.len().saturating_add(d.can_collect()) > limit {
            return Err(TooLarge);
        }
        d.collect_to_writer(&mut self.pending).map_err(|_| Format)?;
        if matches!(self.stage, Stage::Trailer) {
            // ruzstd hashes on drain, so compare only after collecting the last window.
            if d.get_checksum_from_data().ok_or(Missing)?
                != d.get_calculated_checksum().ok_or(Format)?
            {
                return Err(Mismatch);
            }
            if self
                .expected
                .is_some_and(|n| n != self.pending.len() as u64)
            {
                return Err(Format);
            }
            self.stage = Stage::Header;
            return Ok(Step::Verified(n, std::mem::take(&mut self.pending)));
        }
        if last {
            self.stage = Stage::Trailer;
        }
        Ok(Step::Progress(n))
    }

    pub fn frame(&mut self, input: &mut &[u8], limit: usize) -> Result<Vec<u8>, Error> {
        loop {
            match self.step(input, limit)? {
                Step::NeedInput => return Err(self.incomplete()),
                Step::Progress(n) => *input = &input[n..],
                Step::Verified(n, bytes) => {
                    *input = &input[n..];
                    return Ok(bytes);
                }
            }
        }
    }
}

/// Decode an entire bounded storage object, including an explicit frame for an empty one.
pub fn decode(mut input: &[u8], limit: usize) -> Result<Vec<u8>, Error> {
    let mut decoder = Decoder::default();
    let mut result = decoder.frame(&mut input, limit.min(CHUNK))?;
    while !input.is_empty() {
        if !result.len().is_multiple_of(CHUNK) || result.is_empty() {
            return Err(Error::Format);
        }
        let part = decoder.frame(&mut input, (limit - result.len()).min(CHUNK))?;
        if part.is_empty() {
            return Err(Error::Format);
        }
        result.extend_from_slice(&part);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn external_frame_limit() {
        for n in [MAX_FRAME, MAX_FRAME + 1] {
            // Bypass the Zeus encoder's 1 MiB write limit.
            let packed = compress_to_vec(vec![0; n].as_slice(), CompressionLevel::Fastest);
            let mut decoder = Decoder::default();
            let result = decoder.frame(&mut packed.as_slice(), MAX_FRAME);
            if n == MAX_FRAME {
                assert_eq!(result.unwrap().len(), n);
            } else {
                assert_eq!(result.unwrap_err(), Error::TooLarge);
            }
        }
    }

    #[test]
    fn independent_frames() {
        for len in [0, 1, CHUNK, CHUNK + 5] {
            let data = vec![42; len];
            let mut packed = vec![];
            write(&mut packed, &data).unwrap();
            assert_eq!(packed[4] & 4, 4);
            assert_eq!(decode(&packed, len).unwrap(), data);
            let mut absent = packed.clone();
            absent[4] &= !4;
            assert_eq!(decode(&absent, len), Err(Error::Missing));
            assert_eq!(
                decode(&packed[..packed.len() - 1], len),
                Err(Error::Missing)
            );
            *packed.last_mut().unwrap() ^= 1;
            assert_eq!(decode(&packed, len), Err(Error::Mismatch));
        }
    }
}
