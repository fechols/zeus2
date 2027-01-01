//! Source lines for places in a program: the DWARF of the module as it was
//! linked (`build/NAME.debug.wasm`, which a cartridge's build leaves beside
//! the cartridge: the cartridge itself carries the module without it).
//!
//! A place is an offset in the module's file, as Zeus backtraces and
//! a debugger give it; DWARF counts from the start of the code section's
//! contents. Stripping the debugging sections leaves everything before them
//! where it was, so the offsets of the stripped module are those of the
//! one with DWARF: `matches` checks that the code is the same.

use std::borrow::Cow;
use std::sync::Arc;

type Reader = gimli::EndianArcSlice<gimli::LittleEndian>;

pub struct Symbols {
    pub(super) context: addr2line::Context<Reader>,
    /// Where the code section's contents begin in the module, and end.
    pub(super) code: std::ops::Range<usize>,
    /// The code section's hash.
    code_hash: [u8; 32],
}

/// A function at a place in the program, and the source line there.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    pub function: Option<String>,
    pub file: Option<String>,
    /// 0: not known.
    pub line: u64,
}

// SAFETY: `addr2line::Context` holds lazily made tables in cells that are
// not `Sync`; every use of one here is under `Shared`'s lock of it.
unsafe impl Send for Symbols {}

/// A module's sections: the id, the name of a custom one, and where its
/// contents are.
fn sections(wasm: &[u8]) -> Vec<(u8, &str, std::ops::Range<usize>)> {
    fn leb(wasm: &[u8], at: &mut usize) -> Option<usize> {
        let (mut value, mut shift) = (0usize, 0);
        loop {
            let byte = *wasm.get(*at)?;
            *at += 1;
            value |= ((byte & 0x7F) as usize) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
            shift += 7;
            if shift > 35 {
                return None;
            }
        }
    }
    let mut all = Vec::new();
    if !wasm.starts_with(b"\0asm") {
        return all;
    }
    let mut at = 8;
    while at < wasm.len() {
        let id = wasm[at];
        at += 1;
        let Some(size) = leb(wasm, &mut at) else { break };
        let Some(end) = at.checked_add(size).filter(|&e| e <= wasm.len()) else {
            break;
        };
        let (mut name, mut start) = ("", at);
        if id == 0 {
            let mut p = at;
            if let Some(len) = leb(wasm, &mut p)
                && let Some(text) = wasm.get(p..p + len).and_then(|b| std::str::from_utf8(b).ok())
            {
                (name, start) = (text, p + len);
            }
        }
        all.push((id, name, start..end));
        at = end;
    }
    all
}

/// Where a module's code section's contents are, and their hash.
fn code_of(wasm: &[u8]) -> Option<(std::ops::Range<usize>, [u8; 32])> {
    let (_, _, code) = sections(wasm).into_iter().find(|s| s.0 == 10)?;
    let hash = {
        use sha2::Digest;
        sha2::Sha256::digest(&wasm[code.clone()]).into()
    };
    Some((code, hash))
}

/// An import section's contents with its functions before what else it
/// imports, or nothing where they are.
fn functions_first(section: &[u8]) -> Option<Vec<u8>> {
    use wasmparser::{BinaryReader, ImportSectionReader, Imports, TypeRef};
    let mut entries = ImportSectionReader::new(BinaryReader::new(section, 0))
        .ok()?
        .into_iter();
    let first = entries.original_position() as usize;
    let (mut functions, mut others, mut at, mut late) = (Vec::new(), Vec::new(), first, false);
    while let Some(entry) = entries.next() {
        let Imports::Single(_, import) = entry.ok()? else {
            return None;
        };
        let end = entries.original_position() as usize;
        let bytes = section.get(at..end)?;
        if matches!(import.ty, TypeRef::Func(_)) {
            late |= !others.is_empty();
            functions.extend_from_slice(bytes);
        } else {
            others.extend_from_slice(bytes);
        }
        at = end;
    }
    (late && at == section.len()).then(|| [&section[..first], &functions, &others].concat())
}

/// `wasm` as LLDB can read it, or nothing where that is `wasm` itself.
///
/// It counts the imported functions, to know which name is whose, by
/// reading one number for each import. A memory's has more, and what follows
/// it is read as something else. Here the memory comes after the functions:
/// the order between the two means nothing to WebAssembly.
///
/// LLDB takes every WebAssembly file for one of 32-bit addresses. Of the 8
/// bytes of a `DW_OP_addr` (where a global variable is) it reads 4, and
/// takes the 4 that follow for instructions. Here such an address under
/// 4 GiB is written in 4 bytes, and 4 `DW_OP_nop` fill its place, so that
/// nothing moves. One past 4 GiB stays: LLDB's own addresses of
/// WebAssembly memory have 32 bits.
pub fn for_lldb(wasm: &[u8]) -> Option<Vec<u8>> {
    let all = sections(wasm);
    let part = |name: &str| {
        all.iter()
            .find(|s| s.0 == 0 && s.1 == name)
            .map_or(0..0, |s| s.2.clone())
    };
    type Slice<'a> = gimli::EndianSlice<'a, gimli::LittleEndian>;
    let dwarf =
        gimli::Dwarf::load(|id| Ok::<_, gimli::Error>(Slice::new(&wasm[part(id.name())], gimli::LittleEndian))).ok()?;
    // Where in the file each 8-byte address is.
    let mut found = std::collections::BTreeSet::new();
    let mut look = |e: gimli::Expression<Slice>, encoding: gimli::Encoding| {
        // An expression is a slice of the file: its place is its pointer's.
        let Some(start) = (e.0.slice().as_ptr() as usize).checked_sub(wasm.as_ptr() as usize) else {
            return;
        };
        let mut ops = e.operations(encoding);
        let mut at = 0;
        while let Ok(Some(op)) = ops.next() {
            if matches!(op, gimli::Operation::Address { address } if address <= u32::MAX as u64)
                && encoding.address_size == 8
            {
                found.insert(start + at + 1);
            }
            at = ops.offset_from(&e);
        }
    };
    let mut units = dwarf.units();
    while let Ok(Some(header)) = units.next() {
        let encoding = header.encoding();
        let Ok(unit) = dwarf.unit(header) else { continue };
        let mut entries = unit.entries();
        while let Ok(Some(entry)) = entries.next_dfs() {
            for attr in entry.attrs() {
                if let Some(e) = attr.exprloc_value() {
                    look(e, encoding);
                } else if let Ok(Some(mut list)) = dwarf.attr_locations(&unit, attr.value()) {
                    while let Ok(Some(l)) = list.next() {
                        look(l.data, encoding);
                    }
                }
            }
        }
    }
    let imports = all
        .iter()
        .find(|s| s.0 == 2)
        .and_then(|s| Some((s.2.clone(), functions_first(&wasm[s.2.clone()])?)));
    if found.is_empty() && imports.is_none() {
        return None;
    }
    const NOP: u8 = 0x96;
    let mut out = wasm.to_vec();
    if let Some((place, bytes)) = imports {
        out[place].copy_from_slice(&bytes);
    }
    for at in found {
        out[at + 4..at + 8].fill(NOP);
    }
    Some(out)
}

impl Symbols {
    /// The DWARF of `wasm`, if it has any.
    pub fn of(wasm: &[u8]) -> Result<Symbols, String> {
        let all = sections(wasm);
        let (code, code_hash) = code_of(wasm).ok_or("not a WebAssembly module with code")?;
        if !all.iter().any(|s| s.1 == ".debug_info") {
            return Err("the module has no debugging information (.debug_info)".into());
        }
        let load = |id: gimli::SectionId| -> Result<Reader, gimli::Error> {
            let data = all
                .iter()
                .find(|s| s.0 == 0 && s.1 == id.name())
                .map_or(Cow::Borrowed(&[][..]), |s| Cow::Borrowed(&wasm[s.2.clone()]));
            Ok(gimli::EndianArcSlice::new(Arc::from(&*data), gimli::LittleEndian))
        };
        let dwarf = gimli::Dwarf::load(load).map_err(|e| e.to_string())?;
        let context = addr2line::Context::from_dwarf(dwarf).map_err(|e| e.to_string())?;
        Ok(Symbols {
            context,
            code,
            code_hash,
        })
    }

    /// Whether `module` (a cartridge's) has the code these lines are of.
    pub fn matches(&self, module: &[u8]) -> bool {
        code_of(module).is_some_and(|(code, hash)| code == self.code && hash == self.code_hash)
    }

    /// The same in parts: the function, file and line of the instruction at
    /// `offset`, innermost first, the function it was compiled into last.
    pub fn frames(&self, offset: usize) -> Vec<Frame> {
        let mut out = Vec::new();
        let Some(addr) = offset.checked_sub(self.code.start).filter(|_| offset < self.code.end) else {
            return out;
        };
        let Ok(mut frames) = self.context.find_frames(addr as u64).skip_all_loads() else {
            return out;
        };
        while let Ok(Some(frame)) = frames.next() {
            let function = frame
                .function
                .as_ref()
                .and_then(|f| f.demangle().ok().map(|n| n.into_owned()));
            let file = frame.location.as_ref().and_then(|l| l.file).map(str::to_owned);
            let line = frame.location.as_ref().and_then(|l| l.line).map_or(0, u64::from);
            out.push(Frame { function, file, line });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A module with one code section and the DWARF of a variable at each
    /// of `expressions`.
    fn module(expressions: &[Vec<u8>]) -> Vec<u8> {
        let mut unit = vec![4, 0, 0, 0, 0, 0, 8, 1]; // version 4, abbreviations at 0, addresses of 8 bytes; the unit
        for e in expressions {
            unit.extend([2, e.len() as u8]);
            unit.extend(e);
        }
        unit.push(0);
        let info = [&(unit.len() as u32).to_le_bytes()[..], &unit].concat();
        // 1: a unit with children; 2: a variable with a location (an exprloc).
        let abbrev = [1, 0x11, 1, 0, 0, 2, 0x34, 0, 2, 0x18, 0, 0, 0];
        let mut wasm = b"\0asm\x01\0\0\0".to_vec();
        for (name, data) in [(".debug_abbrev", &abbrev[..]), (".debug_info", &info)] {
            let size = 1 + name.len() + data.len();
            assert!(size < 128);
            wasm.extend([0, size as u8, name.len() as u8]);
            wasm.extend(name.as_bytes());
            wasm.extend(data);
        }
        wasm
    }

    fn address(a: u64) -> Vec<u8> {
        [&[3][..], &a.to_le_bytes()].concat()
    }

    #[test]
    fn lldb_is_given_addresses_of_32_bits_and_nothing_moves() {
        let near = address(0x12_3456);
        let far = address(6 << 30);
        let last = address(u32::MAX as u64);
        let more = [&near[..], &[0x23, 8]].concat(); // the address, plus 8
        let plain = vec![0x91, 0x03]; // a place in the frame, whose operand is not an address
        let wasm = module(&[near.clone(), far.clone(), last.clone(), more.clone(), plain.clone()]);
        let nops = |mut e: Vec<u8>| {
            e[5..9].fill(0x96);
            e
        };
        let expected = module(&[nops(near), far.clone(), nops(last), nops(more), plain.clone()]);
        assert_eq!(for_lldb(&wasm).unwrap(), expected);
        // Again there is nothing to do, nor in a module with no such address.
        let far = module(&[far, plain]);
        assert_eq!(for_lldb(&far), None);
        assert_eq!(for_lldb(b"\0asm\x01\0\0\0"), None);
        // The memory goes after the functions, which keep their order.
        let memory = b"\x03env\x06memory\x02\x07\x11\x80\x80\x04";
        let imports = |parts: [&[u8]; 3]| {
            let body = [&[3][..], &parts.concat()].concat();
            [b"\0asm\x01\0\0\0\x02", &[body.len() as u8][..], &body].concat()
        };
        let given = imports([b"\x01z\x01a\x00\x05", memory, b"\x01z\x01b\x00\x06"]);
        let last = imports([b"\x01z\x01a\x00\x05", b"\x01z\x01b\x00\x06", memory]);
        assert_eq!(for_lldb(&given).unwrap(), last);
        assert_eq!(for_lldb(&last), None);
        // What cannot be read is left, not a panic.
        for n in 0..wasm.len() {
            let _ = for_lldb(&wasm[..n]);
        }
    }
}
