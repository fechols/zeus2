//! `webgpu.h`'s numbers as wgpu's types. An enumeration's 0 is the header's
//! "undefined", which means WebGPU's default where it has one.

use crate::abi::{self, enums, flags};
use wgpu::{AstcBlock as B, AstcChannel as C, TextureFormat as F};

type R<T> = Result<T, String>;

const fn astc(block: B, srgb: bool) -> F {
    F::Astc { block, channel: if srgb { C::UnormSrgb } else { C::Unorm } }
}

/// `WGPUTextureFormat`, in the header's order from 1.
const FORMATS: [F; 101] = [
    F::R8Unorm,
    F::R8Snorm,
    F::R8Uint,
    F::R8Sint,
    F::R16Unorm,
    F::R16Snorm,
    F::R16Uint,
    F::R16Sint,
    F::R16Float,
    F::Rg8Unorm,
    F::Rg8Snorm,
    F::Rg8Uint,
    F::Rg8Sint,
    F::R32Float,
    F::R32Uint,
    F::R32Sint,
    F::Rg16Unorm,
    F::Rg16Snorm,
    F::Rg16Uint,
    F::Rg16Sint,
    F::Rg16Float,
    F::Rgba8Unorm,
    F::Rgba8UnormSrgb,
    F::Rgba8Snorm,
    F::Rgba8Uint,
    F::Rgba8Sint,
    F::Bgra8Unorm,
    F::Bgra8UnormSrgb,
    F::Rgb10a2Uint,
    F::Rgb10a2Unorm,
    F::Rg11b10Ufloat,
    F::Rgb9e5Ufloat,
    F::Rg32Float,
    F::Rg32Uint,
    F::Rg32Sint,
    F::Rgba16Unorm,
    F::Rgba16Snorm,
    F::Rgba16Uint,
    F::Rgba16Sint,
    F::Rgba16Float,
    F::Rgba32Float,
    F::Rgba32Uint,
    F::Rgba32Sint,
    F::Stencil8,
    F::Depth16Unorm,
    F::Depth24Plus,
    F::Depth24PlusStencil8,
    F::Depth32Float,
    F::Depth32FloatStencil8,
    F::Bc1RgbaUnorm,
    F::Bc1RgbaUnormSrgb,
    F::Bc2RgbaUnorm,
    F::Bc2RgbaUnormSrgb,
    F::Bc3RgbaUnorm,
    F::Bc3RgbaUnormSrgb,
    F::Bc4RUnorm,
    F::Bc4RSnorm,
    F::Bc5RgUnorm,
    F::Bc5RgSnorm,
    F::Bc6hRgbUfloat,
    F::Bc6hRgbFloat,
    F::Bc7RgbaUnorm,
    F::Bc7RgbaUnormSrgb,
    F::Etc2Rgb8Unorm,
    F::Etc2Rgb8UnormSrgb,
    F::Etc2Rgb8A1Unorm,
    F::Etc2Rgb8A1UnormSrgb,
    F::Etc2Rgba8Unorm,
    F::Etc2Rgba8UnormSrgb,
    F::EacR11Unorm,
    F::EacR11Snorm,
    F::EacRg11Unorm,
    F::EacRg11Snorm,
    astc(B::B4x4, false),
    astc(B::B4x4, true),
    astc(B::B5x4, false),
    astc(B::B5x4, true),
    astc(B::B5x5, false),
    astc(B::B5x5, true),
    astc(B::B6x5, false),
    astc(B::B6x5, true),
    astc(B::B6x6, false),
    astc(B::B6x6, true),
    astc(B::B8x5, false),
    astc(B::B8x5, true),
    astc(B::B8x6, false),
    astc(B::B8x6, true),
    astc(B::B8x8, false),
    astc(B::B8x8, true),
    astc(B::B10x5, false),
    astc(B::B10x5, true),
    astc(B::B10x6, false),
    astc(B::B10x6, true),
    astc(B::B10x8, false),
    astc(B::B10x8, true),
    astc(B::B10x10, false),
    astc(B::B10x10, true),
    astc(B::B12x10, false),
    astc(B::B12x10, true),
    astc(B::B12x12, false),
    astc(B::B12x12, true),
];
const _: () = assert!(enums::texture_format::ASTC_12X12_UNORM_SRGB as usize == FORMATS.len());
const _: () = assert!(enums::texture_format::RGBA8_UNORM == 22 && enums::texture_format::BC7_RGBA_UNORM == 62);

/// A format, or None for "undefined". A compressed format is the host's
/// GPU's to have or not (`wgpuDeviceHasFeature`): the device refuses one
/// it has not.
pub fn format_or_none(v: u32) -> R<Option<F>> {
    match v {
        0 => Ok(None),
        v => match FORMATS.get(v as usize - 1).copied() {
            Some(f) => Ok(Some(f)),
            None => Err(format!("{v} is not a texture format")),
        },
    }
}

pub fn format(v: u32) -> R<F> {
    format_or_none(v)?.ok_or("a texture format is needed".into())
}

/// A table of an enumeration's values from 1, with what 0 means.
fn pick<T: Copy>(what: &str, v: u32, undefined: Option<T>, from_one: &[T]) -> R<T> {
    match v {
        0 => undefined.ok_or(format!("{what} is needed")),
        v => from_one.get(v as usize - 1).copied().ok_or(format!("{v} is not {what}")),
    }
}

pub fn vertex_format(v: u32) -> R<wgpu::VertexFormat> {
    use wgpu::VertexFormat::*;
    pick(
        "a vertex format",
        v,
        None,
        &[
            Uint8, Uint8x2, Uint8x4, Sint8, Sint8x2, Sint8x4, Unorm8, Unorm8x2, Unorm8x4, Snorm8, Snorm8x2, Snorm8x4, Uint16, Uint16x2,
            Uint16x4, Sint16, Sint16x2, Sint16x4, Unorm16, Unorm16x2, Unorm16x4, Snorm16, Snorm16x2, Snorm16x4, Float16, Float16x2,
            Float16x4, Float32, Float32x2, Float32x3, Float32x4, Uint32, Uint32x2, Uint32x3, Uint32x4, Sint32, Sint32x2, Sint32x3,
            Sint32x4, Unorm10_10_10_2, Unorm8x4Bgra,
        ],
    )
}

pub fn address_mode(v: u32) -> R<wgpu::AddressMode> {
    use wgpu::AddressMode::*;
    pick("an address mode", v, Some(ClampToEdge), &[ClampToEdge, Repeat, MirrorRepeat])
}

pub fn filter(v: u32) -> R<wgpu::FilterMode> {
    use wgpu::FilterMode::*;
    pick("a filter", v, Some(Nearest), &[Nearest, Linear])
}

pub fn mipmap_filter(v: u32) -> R<wgpu::MipmapFilterMode> {
    use wgpu::MipmapFilterMode::*;
    pick("a mipmap filter", v, Some(Nearest), &[Nearest, Linear])
}

pub fn topology(v: u32) -> R<wgpu::PrimitiveTopology> {
    use wgpu::PrimitiveTopology::*;
    pick("a topology", v, Some(TriangleList), &[PointList, LineList, LineStrip, TriangleList, TriangleStrip])
}

pub fn front_face(v: u32) -> R<wgpu::FrontFace> {
    pick("a front face", v, Some(wgpu::FrontFace::Ccw), &[wgpu::FrontFace::Ccw, wgpu::FrontFace::Cw])
}

pub fn cull_mode(v: u32) -> R<Option<wgpu::Face>> {
    pick("a cull mode", v, Some(None), &[None, Some(wgpu::Face::Front), Some(wgpu::Face::Back)])
}

pub fn compare(v: u32) -> R<Option<wgpu::CompareFunction>> {
    use wgpu::CompareFunction::*;
    pick(
        "a compare function",
        v,
        Some(None),
        &[Some(Never), Some(Less), Some(Equal), Some(LessEqual), Some(Greater), Some(NotEqual), Some(GreaterEqual), Some(Always)],
    )
}

pub fn stencil_op(v: u32) -> R<wgpu::StencilOperation> {
    use wgpu::StencilOperation::*;
    pick("a stencil operation", v, Some(Keep), &[Keep, Zero, Replace, Invert, IncrementClamp, DecrementClamp, IncrementWrap, DecrementWrap])
}

pub fn stencil_face(f: &abi::StencilFaceState) -> R<wgpu::StencilFaceState> {
    Ok(wgpu::StencilFaceState {
        compare: compare(f.compare)?.unwrap_or(wgpu::CompareFunction::Always),
        fail_op: stencil_op(f.fail_op)?,
        depth_fail_op: stencil_op(f.depth_fail_op)?,
        pass_op: stencil_op(f.pass_op)?,
    })
}

fn blend_factor(v: u32, undefined: wgpu::BlendFactor) -> R<wgpu::BlendFactor> {
    use wgpu::BlendFactor::*;
    pick(
        "a blend factor",
        v,
        Some(undefined),
        &[
            Zero,
            One,
            Src,
            OneMinusSrc,
            SrcAlpha,
            OneMinusSrcAlpha,
            Dst,
            OneMinusDst,
            DstAlpha,
            OneMinusDstAlpha,
            SrcAlphaSaturated,
            Constant,
            OneMinusConstant,
            Src1,
            OneMinusSrc1,
            Src1Alpha,
            OneMinusSrc1Alpha,
        ],
    )
}

pub fn blend_component(c: &abi::BlendComponent) -> R<wgpu::BlendComponent> {
    use wgpu::BlendOperation::*;
    Ok(wgpu::BlendComponent {
        operation: pick("a blend operation", c.operation, Some(Add), &[Add, Subtract, ReverseSubtract, Min, Max])?,
        src_factor: blend_factor(c.src_factor, wgpu::BlendFactor::One)?,
        dst_factor: blend_factor(c.dst_factor, wgpu::BlendFactor::Zero)?,
    })
}

pub fn load<V>(v: u32, clear: V) -> R<wgpu::LoadOp<V>> {
    match v {
        enums::load_op::LOAD => Ok(wgpu::LoadOp::Load),
        enums::load_op::CLEAR => Ok(wgpu::LoadOp::Clear(clear)),
        v => Err(format!("{v} is not a load operation")),
    }
}

pub fn store(v: u32) -> R<wgpu::StoreOp> {
    pick("a store operation", v, None, &[wgpu::StoreOp::Store, wgpu::StoreOp::Discard])
}

/// What the console's GPU has where its host does: the features WebGPU
/// names that both the smallest console's GPU (the Raspberry Pi 5's V3D
/// 7.1) and a desktop's (an RTX 5080) have, measured, and the 16-bit norm formats, which both have too and
/// which `webgpu.h` names only with more (TextureFormatsTier1 has snorm
/// formats rendered to, which the Pi's has not). Not: the desktop's
/// depth32float-stencil8, float32-filterable and -blendable and
/// bgra8unorm-storage, and either's compressed formats.
pub const FEATURES: wgpu::Features = wgpu::Features::DEPTH_CLIP_CONTROL
    .union(wgpu::Features::TIMESTAMP_QUERY)
    .union(wgpu::Features::INDIRECT_FIRST_INSTANCE)
    .union(wgpu::Features::SHADER_F16)
    .union(wgpu::Features::RG11B10UFLOAT_RENDERABLE)
    .union(wgpu::Features::CLIP_DISTANCES)
    .union(wgpu::Features::SUBGROUP)
    .union(wgpu::Features::DUAL_SOURCE_BLENDING)
    .union(wgpu::Features::TEXTURE_FORMAT_16BIT_NORM)
    .union(COMPRESSION);
/// The compressed formats, which differ from host to host: a desktop's GPU
/// has BC, the Pi's ETC2 and ASTC.
pub const COMPRESSION: wgpu::Features =
    wgpu::Features::TEXTURE_COMPRESSION_BC.union(wgpu::Features::TEXTURE_COMPRESSION_ETC2).union(wgpu::Features::TEXTURE_COMPRESSION_ASTC);

/// The host's name for a feature of the header's (`WGPUFeatureName`); None
/// for one no console has.
pub fn feature(name: u32) -> Option<wgpu::Features> {
    use enums::feature_name as n;
    Some(match name {
        // What every WebGPU has.
        n::CORE_FEATURES_AND_LIMITS => wgpu::Features::empty(),
        n::DEPTH_CLIP_CONTROL => wgpu::Features::DEPTH_CLIP_CONTROL,
        n::TIMESTAMP_QUERY => wgpu::Features::TIMESTAMP_QUERY,
        n::INDIRECT_FIRST_INSTANCE => wgpu::Features::INDIRECT_FIRST_INSTANCE,
        n::SHADER_F16 => wgpu::Features::SHADER_F16,
        n::RG11B10_UFLOAT_RENDERABLE => wgpu::Features::RG11B10UFLOAT_RENDERABLE,
        n::SUBGROUPS => wgpu::Features::SUBGROUP,
        n::CLIP_DISTANCES => wgpu::Features::CLIP_DISTANCES,
        n::DUAL_SOURCE_BLENDING => wgpu::Features::DUAL_SOURCE_BLENDING,
        n::TEXTURE_COMPRESSION_BC => wgpu::Features::TEXTURE_COMPRESSION_BC,
        n::TEXTURE_COMPRESSION_ETC2 => wgpu::Features::TEXTURE_COMPRESSION_ETC2,
        n::TEXTURE_COMPRESSION_ASTC => wgpu::Features::TEXTURE_COMPRESSION_ASTC,
        _ => return None,
    })
}

pub fn index_format(v: u32) -> R<wgpu::IndexFormat> {
    pick("an index format", v, None, &[wgpu::IndexFormat::Uint16, wgpu::IndexFormat::Uint32])
}

pub fn step_mode(v: u32) -> R<wgpu::VertexStepMode> {
    pick("a step mode", v, Some(wgpu::VertexStepMode::Vertex), &[wgpu::VertexStepMode::Vertex, wgpu::VertexStepMode::Instance])
}

pub fn dimension(v: u32) -> R<wgpu::TextureDimension> {
    use wgpu::TextureDimension::*;
    pick("a texture's dimension", v, Some(D2), &[D1, D2, D3])
}

pub fn view_dimension(v: u32) -> R<Option<wgpu::TextureViewDimension>> {
    use wgpu::TextureViewDimension::*;
    pick("a view's dimension", v, Some(None), &[Some(D1), Some(D2), Some(D2Array), Some(Cube), Some(CubeArray), Some(D3)])
}

pub fn aspect(v: u32) -> R<wgpu::TextureAspect> {
    use wgpu::TextureAspect::*;
    pick("an aspect", v, Some(All), &[All, StencilOnly, DepthOnly])
}

/// Flags, each of the header's bits to one of wgpu's.
fn bits<T: Copy + core::ops::BitOr<Output = T>>(what: &str, v: u64, none: T, table: &[(u64, T)]) -> R<T> {
    let mut out = none;
    let mut left = v;
    for &(bit, flag) in table {
        if v & bit != 0 {
            out = out | flag;
            left &= !bit;
        }
    }
    if left != 0 { Err(format!("{left:#x} is not {what}")) } else { Ok(out) }
}

pub fn buffer_usage(v: u64) -> R<wgpu::BufferUsages> {
    use flags::buffer_usage as h;
    use wgpu::BufferUsages as U;
    bits(
        "a buffer usage",
        v,
        U::empty(),
        &[
            (h::MAP_READ, U::MAP_READ),
            (h::MAP_WRITE, U::MAP_WRITE),
            (h::COPY_SRC, U::COPY_SRC),
            (h::COPY_DST, U::COPY_DST),
            (h::INDEX, U::INDEX),
            (h::VERTEX, U::VERTEX),
            (h::UNIFORM, U::UNIFORM),
            (h::STORAGE, U::STORAGE),
            (h::INDIRECT, U::INDIRECT),
            (h::QUERY_RESOLVE, U::QUERY_RESOLVE),
        ],
    )
}

pub fn texture_usage(v: u64) -> R<wgpu::TextureUsages> {
    use flags::texture_usage as h;
    use wgpu::TextureUsages as U;
    bits(
        "a texture usage",
        v,
        U::empty(),
        &[
            (h::COPY_SRC, U::COPY_SRC),
            (h::COPY_DST, U::COPY_DST),
            (h::TEXTURE_BINDING, U::TEXTURE_BINDING),
            (h::STORAGE_BINDING, U::STORAGE_BINDING),
            (h::RENDER_ATTACHMENT, U::RENDER_ATTACHMENT),
            (h::TRANSIENT_ATTACHMENT, U::TRANSIENT_ATTACHMENT),
        ],
    )
}

pub fn color_writes(v: u64) -> R<wgpu::ColorWrites> {
    use flags::color_write_mask as h;
    use wgpu::ColorWrites as W;
    bits("a colour mask", v, W::empty(), &[(h::RED, W::RED), (h::GREEN, W::GREEN), (h::BLUE, W::BLUE), (h::ALPHA, W::ALPHA)])
}

/// `WGPUErrorType` of an error.
pub fn error_type(e: &wgpu::Error) -> u32 {
    match e {
        wgpu::Error::OutOfMemory { .. } => enums::error_type::OUT_OF_MEMORY,
        wgpu::Error::Validation { .. } => enums::error_type::VALIDATION,
        wgpu::Error::Internal { .. } => enums::error_type::INTERNAL,
    }
}

/// Whether a scope with `WGPUErrorFilter` `filter` catches an error of `ty`.
pub fn catches(filter: u32, ty: u32) -> bool {
    matches!(
        (filter, ty),
        (enums::error_filter::VALIDATION, enums::error_type::VALIDATION)
            | (enums::error_filter::OUT_OF_MEMORY, enums::error_type::OUT_OF_MEMORY)
            | (enums::error_filter::INTERNAL, enums::error_type::INTERNAL)
    )
}

pub fn shader_stages(v: u64) -> R<wgpu::ShaderStages> {
    use flags::shader_stage as s;
    bits("shader stages", v, wgpu::ShaderStages::NONE, &[
        (s::VERTEX, wgpu::ShaderStages::VERTEX),
        (s::FRAGMENT, wgpu::ShaderStages::FRAGMENT),
        (s::COMPUTE, wgpu::ShaderStages::COMPUTE),
    ])
}

/// Pipelines and bundles declare attachment formats before a texture exists.
/// They must accept the same usages and sample counts as texture creation.
pub fn check_texture(format: F, usage: wgpu::TextureUsages, samples: u32, features: wgpu::Features) -> R<wgpu::TextureFormatFeatures> {
    let caps = format.guaranteed_format_features(features);
    if !caps.allowed_usages.contains(usage) || !caps.flags.sample_count_supported(samples) {
        return Err(format!("the console does not support {format:?} for {usage:?} with {samples} samples"));
    }
    Ok(caps)
}

pub fn check_storage(format: F, access: wgpu::StorageTextureAccess, features: wgpu::Features) -> R<()> {
    use wgpu::StorageTextureAccess as Access;
    use wgpu::TextureFormatFeatureFlags as Flags;
    let need = match access {
        Access::ReadOnly => Flags::STORAGE_READ_ONLY,
        Access::WriteOnly => Flags::STORAGE_WRITE_ONLY,
        Access::ReadWrite => Flags::STORAGE_READ_WRITE,
        Access::Atomic => return Err("the console has no storage texture atomics".into()),
    };
    if !format.guaranteed_format_features(features).flags.contains(need) {
        return Err(format!("the console does not support {access:?} storage for {format:?}"));
    }
    Ok(())
}

/// A binding of a bind group layout. Of its four kinds (a buffer, a
/// sampler, a texture, a storage texture) one is used, as the header has
/// it: the others' types are "binding not used", which is zero.
pub fn layout_entry(b: &crate::recipe::Binding) -> R<wgpu::BindGroupLayoutEntry> {
    if b.array_size != 0 {
        return Err("arrays of bindings: this console does not have them".into());
    }
    let used = [b.buffer[0], b.sampler, b.texture[0], b.storage[0]];
    if used.iter().filter(|&&t| t != 0).count() != 1 {
        return Err(format!("binding {} of a layout needs one of a buffer, a sampler, a texture and a storage texture", b.binding));
    }
    let dimension = |v: u32| Ok::<_, String>(view_dimension(v)?.unwrap_or(wgpu::TextureViewDimension::D2));
    let ty = if b.buffer[0] != 0 {
        use enums::buffer_binding_type as t;
        wgpu::BindingType::Buffer {
            ty: match b.buffer[0] {
                t::UNDEFINED | t::UNIFORM => wgpu::BufferBindingType::Uniform,
                t::STORAGE => wgpu::BufferBindingType::Storage { read_only: false },
                t::READ_ONLY_STORAGE => wgpu::BufferBindingType::Storage { read_only: true },
                other => return Err(format!("no such buffer binding type: {other}")),
            },
            has_dynamic_offset: b.buffer[1] != 0,
            min_binding_size: std::num::NonZeroU64::new(b.min_size),
        }
    } else if b.sampler != 0 {
        use enums::sampler_binding_type as t;
        wgpu::BindingType::Sampler(match b.sampler {
            t::UNDEFINED | t::FILTERING => wgpu::SamplerBindingType::Filtering,
            t::NON_FILTERING => wgpu::SamplerBindingType::NonFiltering,
            t::COMPARISON => wgpu::SamplerBindingType::Comparison,
            other => return Err(format!("no such sampler binding type: {other}")),
        })
    } else if b.texture[0] != 0 {
        use enums::texture_sample_type as t;
        wgpu::BindingType::Texture {
            sample_type: match b.texture[0] {
                t::UNDEFINED | t::FLOAT => wgpu::TextureSampleType::Float { filterable: true },
                t::UNFILTERABLE_FLOAT => wgpu::TextureSampleType::Float { filterable: false },
                t::DEPTH => wgpu::TextureSampleType::Depth,
                t::SINT => wgpu::TextureSampleType::Sint,
                t::UINT => wgpu::TextureSampleType::Uint,
                other => return Err(format!("no such texture sample type: {other}")),
            },
            view_dimension: dimension(b.texture[1])?,
            multisampled: b.texture[2] != 0,
        }
    } else {
        use enums::storage_texture_access as t;
        wgpu::BindingType::StorageTexture {
            access: match b.storage[0] {
                t::UNDEFINED | t::WRITE_ONLY => wgpu::StorageTextureAccess::WriteOnly,
                t::READ_ONLY => wgpu::StorageTextureAccess::ReadOnly,
                t::READ_WRITE => wgpu::StorageTextureAccess::ReadWrite,
                other => return Err(format!("no such storage texture access: {other}")),
            },
            format: format(b.storage[1])?,
            view_dimension: dimension(b.storage[2])?,
        }
    };
    Ok(wgpu::BindGroupLayoutEntry { binding: b.binding, visibility: shader_stages(b.visibility)?, ty, count: None })
}
