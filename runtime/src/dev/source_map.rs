//! The SDK emits a flat Source Map v3 file next to the cartridge. Ignore
//! sourceRoot and never open a URL or path named by a map.
use serde::Deserialize;
#[derive(Deserialize)]
struct Map<'a> {
    version: u32,
    sources: Vec<String>,
    mappings: &'a str,
}
#[derive(Default)]
pub(super) struct Sources {
    files: Vec<String>,
    // generated line (1-based), generated column (0-based), file, source line
    positions: Vec<(u32, u32, u32, u32)>,
}
fn vlq(bytes: &mut std::str::Bytes<'_>) -> Option<i64> {
    let mut word = 0i64;
    for shift in (0..35).step_by(5) {
        let value = match bytes.next()? {
            c @ b'A'..=b'Z' => c - b'A',
            c @ b'a'..=b'z' => c - b'a' + 26,
            c @ b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        word |= i64::from(value & 31) << shift;
        if value < 32 {
            return Some(if word & 1 != 0 { -(word >> 1) } else { word >> 1 });
        }
    }
    None
}
impl Sources {
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let map: Map<'_> = serde_json::from_slice(bytes).ok()?;
        if map.version != 3 || map.sources.len() > 65536 || map.sources.iter().any(|s| s.len() > 4096) {
            return None;
        }
        let mut positions = vec![];
        let (mut file, mut line) = (0i64, 0i64);
        for (row, text) in map.mappings.split(';').enumerate() {
            let mut column = 0i64;
            for segment in text.split(',').filter(|s| !s.is_empty()) {
                if positions.len() >= 2_000_000 {
                    return None;
                }
                let mut values = segment.bytes();
                column = column.checked_add(vlq(&mut values)?)?;
                let at = (row + 1) as u32;
                let col = u32::try_from(column).ok()?;
                if positions.last().is_some_and(|&(y, x, _, _)| (y, x) > (at, col)) {
                    return None;
                }
                if values.len() == 0 {
                    positions.push((at, col, u32::MAX, 0));
                    continue;
                }
                file = file.checked_add(vlq(&mut values)?)?;
                line = line.checked_add(vlq(&mut values)?)?;
                vlq(&mut values)?;
                if values.len() != 0 {
                    vlq(&mut values)?;
                }
                if values.len() != 0 || file < 0 || file as usize >= map.sources.len() || line < 0 {
                    return None;
                }
                positions.push((at, col, file as u32, u32::try_from(line + 1).ok()?));
            }
        }
        Some(Self {
            files: map.sources,
            positions,
        })
    }
    pub fn source(&self, line: u32, column: u32) -> Option<(&str, u32)> {
        let i = self
            .positions
            .partition_point(|&(y, x, _, _)| (y, x) <= (line, column))
            .checked_sub(1)?;
        let (y, _, file, n) = self.positions[i];
        if y != line {
            return None;
        }
        Some((self.files.get(file as usize)?.as_str(), n))
    }
}
#[test]
fn generated_lines_are_independent() {
    let src = Sources::parse(br#"{"version":3,"sources":["a.js","b.js"],"mappings":"AAAA,ECAE;;ADCA"}"#).unwrap();
    assert_eq!(src.source(1, 0), Some(("a.js", 1)));
    assert_eq!(src.source(1, 2), Some(("b.js", 1)));
    assert_eq!(src.source(2, 2), None);
    assert_eq!(src.source(3, 1), Some(("a.js", 2)));
    assert!(Sources::parse(br#"{"version":3,"sources":[],"mappings":"AAAA"}"#).is_none());
}
