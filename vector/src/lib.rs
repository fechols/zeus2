//! The SVG Vector Graphics Co-Processor's compiler, shared by the packer and
//! the player: SVG in, triangles out. Nothing here touches the GPU.
pub type Result<T> = std::result::Result<T, String>;

mod compiler;
mod mesh;
pub use compiler::compile;
pub use mesh::{GradientStop, Mesh, Op, Part, Span, Vertex};

/// The most bytes of SVG source in one drawing.
pub const SOURCE_MAX: usize = 2 * 1024 * 1024;
/// The most bytes of compiled drawings one cartridge may carry.
pub const ARTWORK_MAX: usize = 64 * 1024 * 1024;

/// What a compiled drawing's file starts with: a name and the version.
const MAGIC: &[u8; 4] = b"ZVG\x01";

impl Mesh {
    /// A compiled drawing as the packer stores it in a cartridge.
    pub fn to_file(&self) -> Result<Vec<u8>> {
        let mut bytes = MAGIC.to_vec();
        bytes.extend(postcard::to_allocvec(self).map_err(|e| e.to_string())?);
        if bytes.len() > ARTWORK_MAX {
            return Err("compiled drawing exceeds 64 MiB".into());
        }
        Ok(bytes)
    }

    /// Reads and checks a drawing a cartridge gives: nothing in it is trusted.
    pub fn from_file(bytes: &[u8]) -> Result<Mesh> {
        let body = bytes.strip_prefix(MAGIC).ok_or("not a compiled drawing of this version")?;
        let (mesh, extra) = postcard::take_from_bytes::<Mesh>(body).map_err(|_| "invalid compiled drawing")?;
        if !extra.is_empty() {
            return Err("bytes after the compiled drawing".into());
        }
        mesh.check()?;
        Ok(mesh)
    }
}
