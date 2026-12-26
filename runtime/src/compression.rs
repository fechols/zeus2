//! Compression Streams: what `CompressionStream` and `DecompressionStream`
//! do, for "deflate", "deflate-raw", "gzip" and "zstd".
//!
//! A stream holds little: it takes at most `LIMIT` bytes that it has not
//! worked through, and works only while less than `AHEAD` bytes wait to be
//! read. Whatever a cartridge writes, the console's memory is not its to fill.
use flate2::{Compress, Compression, Crc, FlushCompress, Status};
use miniz_oxide::{
    DataFormat, MZError, MZFlush, MZStatus,
    inflate::{
        TINFLStatus,
        stream::{InflateState, inflate},
    },
};
use zeus_cart::zstd;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Failure {
    Format,
    Integrity(&'static str),
}
use Failure::{Format, Integrity};

/// The most a stream takes in one write, or keeps unread by its decoder.
pub(crate) const LIMIT: usize = zstd::CHUNK;
/// A stream makes no more while this much waits to be read.
const AHEAD: usize = 1 << 20;
/// How many streams a cartridge may have open.
pub(crate) const STREAMS: usize = 64;
pub(crate) struct Stream {
    codec: Codec,
    /// Written and not yet decoded. Only a decoder keeps any.
    input: Vec<u8>,
    /// Made and not yet read.
    output: Vec<u8>,
    offset: usize,
    closed: bool,
    failure: Option<Failure>,
}
enum Codec {
    /// "deflate", "deflate-raw", and "gzip" where there is a checksum.
    Deflate(Compress, Option<Crc>),
    /// `stage`: 0 for gzip's header, 1 the data, 2 gzip's trailer, 3 the end.
    Inflate {
        state: Box<InflateState>,
        crc: Option<Crc>,
        stage: u8,
    },
    /// Whether a frame has been written.
    Zstd(bool),
    Unzstd {
        decoder: Box<zstd::Decoder>,
        any: bool,
    },
}

fn word(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}
/// How long the gzip header that `b` starts with is, once all of it is here.
fn gzip_header(b: &[u8]) -> Result<Option<usize>, Failure> {
    if b.len() < 10 {
        return Ok(None);
    }
    let flags = b[3];
    if b[..3] != [0x1f, 0x8b, 8] || flags & 0xe0 != 0 {
        return Err(Format);
    }
    let mut at = 10;
    if flags & 4 != 0 {
        let Some(n) = b.get(at..at + 2) else {
            return Ok(None);
        };
        at += 2 + u16::from_le_bytes([n[0], n[1]]) as usize;
    }
    for text in [8, 16] {
        if flags & text != 0 {
            let Some(end) = b.get(at..).and_then(|s| s.iter().position(|&c| c == 0)) else {
                return Ok(None);
            };
            at += end + 1;
        }
    }
    if flags & 2 != 0 {
        let Some(check) = b.get(at..at + 2) else {
            return Ok(None);
        };
        let mut crc = Crc::new();
        crc.update(&b[..at]);
        if crc.sum() as u16 != u16::from_le_bytes([check[0], check[1]]) {
            return Err(Integrity("gzip header checksum mismatch"));
        }
        at += 2;
    }
    Ok((at <= b.len()).then_some(at))
}
fn deflate(c: &mut Compress, mut input: &[u8], out: &mut Vec<u8>, finish: bool) -> Result<(), ()> {
    loop {
        out.reserve(input.len() / 2 + 4096);
        let before = c.total_in();
        let flush = if finish {
            FlushCompress::Finish
        } else {
            FlushCompress::None
        };
        let status = c.compress_vec(input, out, flush).map_err(|_| ())?;
        input = &input[(c.total_in() - before) as usize..];
        if if finish {
            status == Status::StreamEnd
        } else {
            input.is_empty()
        } {
            return Ok(());
        }
    }
}

impl Codec {
    /// Decode some of `input`: how much of it that used up, or None if
    /// nothing can be done until there is more.
    fn decode(
        &mut self,
        input: &[u8],
        out: &mut Vec<u8>,
        closed: bool,
    ) -> Result<Option<usize>, Failure> {
        Ok(match self {
            Codec::Inflate { state, crc, stage } => match *stage {
                0 => gzip_header(input)?.inspect(|_| *stage = 1),
                1 => {
                    let made = out.len();
                    out.resize(made + (64 << 10), 0);
                    let r = inflate(state, input, &mut out[made..], MZFlush::None);
                    out.truncate(made + r.bytes_written);
                    if state.last_status() == TINFLStatus::Adler32Mismatch {
                        return Err(Integrity("zlib Adler-32 checksum mismatch"));
                    }
                    let n = r.bytes_consumed;
                    if !matches!(r.status, Ok(_) | Err(MZError::Buf)) {
                        return Err(Format);
                    }
                    if let Some(crc) = crc {
                        crc.update(&out[made..])
                    }
                    if r.status == Ok(MZStatus::StreamEnd) {
                        *stage = if crc.is_some() { 2 } else { 3 }
                    } else if n == 0 && out.len() == made {
                        return Ok(None);
                    }
                    Some(n)
                }
                2 if input.len() < 8 => None,
                2 => {
                    let crc = crc.as_ref().ok_or(Format)?;
                    if (crc.sum(), crc.amount()) != (word(input), word(&input[4..])) {
                        return Err(Integrity("gzip checksum or size mismatch"));
                    }
                    *stage = 3;
                    Some(8)
                }
                // Nothing may follow the end.
                _ if input.is_empty() => None,
                _ => return Err(Format),
            },
            Codec::Unzstd { decoder, any } => {
                use zstd::{Error, Step};
                let error = |e| match e {
                    Error::Missing => Integrity("missing Zstd checksum"),
                    Error::Mismatch => Integrity("Zstd checksum mismatch"),
                    _ => Format,
                };
                match decoder.step(input, zstd::MAX_FRAME).map_err(error)? {
                    Step::NeedInput if closed && !decoder.between_frames() => {
                        return Err(error(decoder.incomplete()));
                    }
                    Step::NeedInput => None,
                    Step::Progress(n) => Some(n),
                    Step::Verified(n, mut data) => {
                        *any = true;
                        if out.is_empty() {
                            *out = data;
                        } else {
                            out.append(&mut data);
                        }
                        Some(n)
                    }
                }
            }
            _ => None,
        })
    }
    /// The format has come to an end where it may stop.
    fn ended(&self) -> bool {
        match self {
            Codec::Inflate { stage, .. } => *stage == 3,
            Codec::Unzstd { decoder, any } => decoder.between_frames() && *any,
            _ => true,
        }
    }
}

impl Stream {
    /// `format` is a `CompressionFormat` of web.h.
    pub(crate) fn new(format: u32, decompress: bool) -> Option<Self> {
        let mut output = vec![];
        let codec = match (format, decompress) {
            (0 | 1, false) => {
                Codec::Deflate(Compress::new(Compression::default(), format == 0), None)
            }
            (2, false) => {
                output.extend([0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 255]);
                Codec::Deflate(
                    Compress::new(Compression::default(), false),
                    Some(Crc::new()),
                )
            }
            (0 | 1, true) => Codec::Inflate {
                state: InflateState::new_boxed(if format == 0 {
                    DataFormat::Zlib
                } else {
                    DataFormat::Raw
                }),
                crc: None,
                stage: 1,
            },
            (2, true) => Codec::Inflate {
                state: InflateState::new_boxed(DataFormat::Raw),
                crc: Some(Crc::new()),
                stage: 0,
            },
            (3, false) => Codec::Zstd(false),
            (3, true) => Codec::Unzstd {
                decoder: Box::default(),
                any: false,
            },
            _ => return None,
        };
        Some(Self {
            codec,
            input: vec![],
            output,
            offset: 0,
            closed: false,
            failure: None,
        })
    }
    pub(crate) fn integrity_error(&self) -> Option<&'static str> {
        if let Some(Integrity(message)) = self.failure {
            Some(message)
        } else {
            None
        }
    }
    fn fail(&mut self) {
        self.failure.get_or_insert(Format);
        (self.input, self.output, self.offset) = (vec![], vec![], 0);
    }
    /// Decode what was written, as far as `AHEAD` lets it go.
    fn pump(&mut self) {
        let (mut used, mut waits) = (0, false);
        while self.failure.is_none() && !waits && self.output.len() - self.offset < AHEAD {
            match self
                .codec
                .decode(&self.input[used..], &mut self.output, self.closed)
            {
                Ok(Some(n)) => used += n,
                Ok(None) => waits = true,
                Err(e) => self.failure = Some(e),
            }
        }
        self.input.drain(..used);
        // It waits for what will not come, or for more than a stream holds.
        let short = self.closed && !(self.input.is_empty() && self.codec.ended());
        if self.failure.is_some() || waits && (short || self.input.len() >= LIMIT) {
            self.fail()
        }
    }
    /// How much the next write may be.
    pub(crate) fn room(&mut self) -> usize {
        self.pump();
        match self.codec {
            _ if self.failure.is_some() || self.closed => 0,
            Codec::Deflate(..) | Codec::Zstd(_) if self.output.len() - self.offset >= AHEAD => 0,
            _ => LIMIT - self.input.len(),
        }
    }
    /// `writer.write(chunk)`: how much of the chunk was taken.
    pub(crate) fn write(&mut self, chunk: &[u8]) -> usize {
        let chunk = &chunk[..chunk.len().min(self.room())];
        let made = match &mut self.codec {
            _ if chunk.is_empty() => Ok(()),
            Codec::Deflate(c, crc) => {
                if let Some(crc) = crc {
                    crc.update(chunk)
                }
                deflate(c, chunk, &mut self.output, false)
            }
            // Each write is a frame: a zstd stream is any number of them.
            Codec::Zstd(any) => {
                *any = true;
                self.output.extend(zstd::encode(chunk));
                Ok(())
            }
            _ => {
                self.input.extend(chunk);
                Ok(())
            }
        };
        match made {
            Ok(()) => self.pump(),
            Err(()) => self.fail(),
        }
        chunk.len()
    }
    /// `writer.close()`: there is no more to write.
    pub(crate) fn close(&mut self) {
        if self.failure.is_some() || self.closed {
            return;
        }
        self.closed = true;
        let made = match &mut self.codec {
            Codec::Deflate(c, crc) => deflate(c, &[], &mut self.output, true).map(|()| {
                if let Some(crc) = crc {
                    self.output
                        .extend([crc.sum(), crc.amount()].map(u32::to_le_bytes).concat())
                }
            }),
            Codec::Zstd(false) => {
                self.output.extend(zstd::encode(&[]));
                Ok(())
            }
            _ => Ok(()),
        };
        match made {
            Ok(()) => self.pump(),
            Err(()) => self.fail(),
        }
    }
    /// `reader.read()`: up to `room` bytes of what the stream has made, none
    /// if it is dry (or, once closed, done), or None if the data was bad.
    pub(crate) fn read(&mut self, room: usize) -> Option<Vec<u8>> {
        self.pump();
        if self.failure.is_some() {
            return None;
        }
        // A small read must not move an entire verified 8 MiB frame each time.
        let end = self.output.len().min(self.offset.saturating_add(room));
        let bytes = self.output[self.offset..end].to_vec();
        self.offset = end;
        if end == self.output.len() {
            self.output.clear();
            self.offset = 0;
        } else if end >= AHEAD && end >= self.output.len() / 2 {
            self.output.drain(..end);
            self.offset = 0;
        }
        Some(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A whole buffer through a stream, written `piece` bytes at a time and
    /// read `room` at a time, as the SDK's `compressArrayBuffer` does it.
    fn through(
        format: u32,
        decompress: bool,
        data: &[u8],
        piece: usize,
        room: usize,
    ) -> Option<Vec<u8>> {
        let mut stream = Stream::new(format, decompress)?;
        let (mut out, mut sent, mut closed) = (vec![], 0, false);
        while !closed {
            if sent < data.len() {
                sent += stream.write(&data[sent..data.len().min(sent + piece)]);
            } else {
                stream.close();
                closed = true;
            }
            loop {
                let part = stream.read(room)?;
                assert!(
                    part.len() <= room
                        && stream.output.len() <= AHEAD + 2 * LIMIT
                        && stream.input.len() <= LIMIT
                );
                if part.is_empty() {
                    break;
                }
                out.extend(part);
            }
        }
        Some(out)
    }
    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }
    /// Text that compresses, then noise that does not.
    fn sample(len: usize) -> Vec<u8> {
        let mut seed = 1u32;
        (0..len)
            .map(|i| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                if i < len / 2 {
                    b"cartridge "[i % 10]
                } else {
                    (seed >> 24) as u8
                }
            })
            .collect()
    }
    const TEXT: &[u8] = b"hello, zeus\n";

    #[test]
    fn round_trips() {
        for format in 0..4 {
            for len in [0, 1, 12, 70_000, 3 << 20] {
                let data = sample(len);
                for (piece, room) in [
                    (1 << 30, 1 << 30),
                    (65536, 4096),
                    (LIMIT + 7, 1000),
                    (977, 1 << 20),
                ] {
                    if len > 100_000 && piece < 1000 {
                        continue;
                    }
                    let packed = through(format, false, &data, piece, room).unwrap();
                    assert!(
                        len < 1000 || packed.len() < len * 3 / 4,
                        "format {format}: {} of {len}",
                        packed.len()
                    );
                    assert!(
                        through(format, true, &packed, piece, room).unwrap() == data,
                        "format {format}, {len} bytes"
                    );
                    assert!(
                        len > 100_000
                            || through(format, true, &packed, 1.max(piece % 5), room).unwrap()
                                == data
                    );
                }
            }
        }
        assert!(Stream::new(4, false).is_none() && Stream::new(4, true).is_none());
    }

    /// What zlib, gzip and zstd themselves wrote (Python's and Node's).
    #[test]
    fn reads_the_real_tools() {
        let lines: String = (0..200)
            .map(|i| format!("line {} of the cartridge\n", i * 7919 % 1000))
            .collect();
        for (format, packed, plain) in [
            (0, "78dacb48cdc9c9d751a84a2d2de602001cf80432", TEXT),
            (1, "cb48cdc9c9d751a84a2d2de60200", TEXT),
            (
                2,
                "1f8b080000000000020acb48cdc9c9d751a84a2d2de60200ab02990a0c000000",
                TEXT,
            ),
            // gzip with a file name and a comment in its header.
            (2, "1f8b08180000000002ff6100620003000000000000000000", b""),
            // zstd: a raw block and a checksum.
            (
                3,
                "28b52ffd240c61000068656c6c6f2c207a6575730ae221c15a",
                TEXT,
            ),
            // zstd -19: a compressed block, a checksum.
            (
                3,
                concat!(
                    "28b52ffd643613050c0026e34714a06b39702f3ccf0455e8659232a59478b0ef260f4b003e003e00242f174d0c49bf15",
                    "7b8f4c47e3a3de208b67244aeba61a13e552b53865ba9a9b864f33a7d6571125429b49b6e2f2d090e97c490110180c20",
                    "30343004081c080e1a0e050b873810282024048e3969faba362152343a5da5654a8876b3d89825f6e1507baf86fe91ea",
                    "82145995e47a4c1aa1faa9ca51916dc1b353d7b3a1f8a9e6e1124e58529acd6103135649ec0d49f26a9163464adb197d",
                    "79a642dba3cea08a3d0ea545a68f8b78a992f864b89673c39f19a2fe8b129279242bae0e993c27953c425e1b56ba05ff",
                    "a6d84e1cf3d1f06dcd21523322fa6559a688e45e91b14aece64c4bde27e8f5a94a70222b925adb9c112a3abd5c51992c",
                    "f875e876668a7f6a287c610580c8a8210891dfff0ca05de6112404ff0881f5030689bc48c6bab5127c1dbe4ea58dbfb7",
                    "ddcaf880ef43a7edb65b3596b82c361e06621e1b69237f8b30d0fa6e388e50179f2e68175b87b6cb06c1707d66a7a71d",
                    "5bbe2da865d1b180ac02f499000c",
                ),
                lines.as_bytes(),
            ),
        ] {
            let packed = hex(packed);
            for piece in [1 << 20, 1, 7] {
                assert!(
                    through(format, true, &packed, piece, 4096).as_deref() == Some(plain),
                    "format {format} by {piece}"
                );
            }
        }
    }

    #[test]
    fn zstd_releases_only_verified_frames() {
        let mut skip = Stream::new(3, true).unwrap();
        skip.write(&[0x50, 0x2a, 0x4d, 0x18, 0, 0, 0, 0]);
        assert_eq!(skip.integrity_error(), Some("missing Zstd checksum"));

        let mut frame = zstd::encode(TEXT);
        let mut stream = Stream::new(3, true).unwrap();
        let last = frame.pop().unwrap();
        for byte in &frame {
            assert_eq!(stream.write(&[*byte]), 1);
            assert!(stream.read(LIMIT).unwrap().is_empty());
        }
        stream.write(&[last]);
        assert_eq!(stream.read(2).unwrap(), &TEXT[..2]);
        assert_eq!(stream.read(LIMIT).unwrap(), &TEXT[2..]);
        stream.write(&frame);
        assert!(stream.read(LIMIT).unwrap().is_empty());
        stream.write(&[last ^ 1]);
        assert!(stream.read(LIMIT).is_none());
        assert_eq!(stream.integrity_error(), Some("Zstd checksum mismatch"));

        let mut stream = Stream::new(3, true).unwrap();
        stream.write(&frame);
        stream.close();
        assert_eq!(stream.integrity_error(), Some("missing Zstd checksum"));
        frame[4] &= !4;
        let mut stream = Stream::new(3, true).unwrap();
        stream.write(&frame);
        assert_eq!(stream.integrity_error(), Some("missing Zstd checksum"));
    }

    #[test]
    fn checksum_failures_are_distinct_from_format_errors() {
        for format in 0..4 {
            let mut stream = Stream::new(format, true).unwrap();
            stream.write(b"bad input");
            stream.close();
            assert!(stream.read(LIMIT).is_none());
            assert_eq!(stream.integrity_error(), None);
        }
        let mut gz = through(2, false, TEXT, LIMIT, LIMIT).unwrap();
        gz[3] |= 2;
        let mut crc = Crc::new();
        crc.update(&gz[..10]);
        gz.splice(10..10, (crc.sum() as u16).to_le_bytes());
        assert_eq!(through(2, true, &gz, 1, LIMIT).unwrap(), TEXT);
        gz[10] ^= 1;
        let mut stream = Stream::new(2, true).unwrap();
        stream.write(&gz);
        assert_eq!(
            stream.integrity_error(),
            Some("gzip header checksum mismatch")
        );
        for format in [0, 2] {
            let mut bad = through(format, false, TEXT, LIMIT, LIMIT).unwrap();
            let tail = bad.len() - if format == 2 { 8 } else { 4 };
            bad[tail] ^= 1;
            let mut stream = Stream::new(format, true).unwrap();
            stream.write(&bad);
            assert!(stream.integrity_error().is_some());
        }
    }

    #[test]
    fn refuses_bad_data() {
        for format in 0..4 {
            let packed = through(format, false, &sample(5000), 1 << 20, 1 << 20).unwrap();
            let bad = |data: &[u8]| {
                for piece in [1 << 20, 3] {
                    assert!(
                        through(format, true, data, piece, 4096).is_none(),
                        "format {format}: {} bytes",
                        data.len()
                    );
                }
            };
            bad(&[]);
            bad(b"not compressed at all, whatever the format is");
            bad(&packed[..packed.len() - 1]);
            bad(&packed[..packed.len() / 2]);
            bad(&[&packed[..], &[0]].concat());
            // Raw DEFLATE alone lacks a checksum.
            let mut flipped = packed.clone();
            flipped[packed.len() / 4] ^= 0x10;
            if matches!(format, 0 | 2 | 3) {
                bad(&flipped);
            }
        }
        // Two zstd frames are one stream; two gzip members are not.
        let twice = |format| {
            let one = through(format, false, TEXT, 1 << 20, 1 << 20).unwrap();
            through(format, true, &[&one[..], &one[..]].concat(), 1 << 20, 4096)
        };
        assert!(twice(3).unwrap() == [TEXT, TEXT].concat() && twice(2).is_none());
        // A frame that asks for more window than a browser gives.
        assert!(
            through(3, true, &hex("28b52ffd040001000099e9d851"), 1 << 20, 4096)
                .unwrap()
                .is_empty()
        );
        assert!(through(3, true, &hex("28b52ffd047801000099e9d851"), 1 << 20, 4096).is_none());
    }

    /// A stream nobody reads stops taking, and keeps only so much.
    #[test]
    fn holds_little() {
        let zeroes = vec![0; 64 << 20];
        for format in 0..4 {
            let packed = through(format, false, &zeroes, LIMIT, 1 << 20).unwrap();
            assert!(packed.len() < 1 << 20);
            let mut stream = Stream::new(format, true).unwrap();
            let mut sent = 0;
            for _ in 0..1000 {
                sent += stream.write(&packed[sent..]);
                assert!(stream.output.len() <= AHEAD + LIMIT && stream.input.len() <= LIMIT);
            }
            // And a writer that is not read does the same.
            let mut stream = Stream::new(format, false).unwrap();
            let taken: usize = (0..100).map(|_| stream.write(&sample(LIMIT))).sum();
            assert!(
                taken <= 4 * LIMIT && stream.output.len() <= AHEAD + 2 * LIMIT,
                "format {format}"
            );
        }
    }
}
