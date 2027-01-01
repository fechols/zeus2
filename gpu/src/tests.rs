//! The engine against a cartridge's calls, on the host's GPU (a host with
//! none passes them by), with shaders assembled here by hand.

use zeus_gpu_abi::Plain;
use zeus_gpu_abi::abi32::{self as abi, ChainedStruct, StringView, flags};
use crate::*;
use std::cell::{Cell, RefCell};

#[path = "vector/tests.rs"]
mod vector;
#[path = "three/tests.rs"]
mod three;

/// A megabyte near the end of guest memory, and where the
/// next structure put in it goes.
struct Ram(RefCell<Vec<u8>>, Cell<u64>, usize);
const BASE: u64 = 0xffe0_0000;
const END: u64 = BASE + (1 << 20);

impl Ram {
    fn new() -> Ram {
        Ram(RefCell::new(vec![0; 1 << 20]), Cell::new(BASE), 0)
    }

    fn range(&self, addr: u64, len: usize) -> Option<std::ops::Range<usize>> {
        let start = usize::try_from(addr.checked_sub(BASE)?).ok()?;
        let end = start.checked_add(len)?;
        (end <= self.0.borrow().len()).then_some(start..end)
    }

    /// The bytes put where nothing is yet: their address.
    fn bytes(&self, bytes: &[u8]) -> u64 {
        let at = self.1.get();
        assert!(self.write(at, bytes));
        self.1.set((at + bytes.len() as u64).next_multiple_of(8));
        at
    }

    fn put<T: Plain>(&self, value: T) -> u64 {
        self.bytes(&value.bytes())
    }

    fn get<T: Plain>(&self, at: u64) -> T {
        T::from_bytes(&self.read(at, size_of::<T>()).unwrap())
    }
}

impl Memory for Ram {
    fn owner(&self) -> usize { self.2 }
    fn read(&self, addr: u64, len: usize) -> Option<Vec<u8>> {
        Some(self.0.borrow()[self.range(addr, len)?].to_vec())
    }

    fn write(&self, addr: u64, bytes: &[u8]) -> bool {
        match self.range(addr, bytes.len()) {
            Some(r) => {
                self.0.borrow_mut()[r].copy_from_slice(bytes);
                true
            }
            None => false,
        }
    }
}

/// An engine with an instance and a device; None on a host with no GPU.
fn engine(ram: &Ram) -> Option<(Engine, u64, u64)> {
    let mut e = Engine::new(true).ok()?;
    for shader in [vertex_shader(), fragment_shader(Fragment::Colour), compute_shader()] {
        e.prepare_shader(&words_bytes(&shader)).unwrap();
    }
    let instance = e.call(ram, call::CREATE_INSTANCE, &[0]);
    let adapter = e.call(ram, spec::REQUEST_ADAPTER, &[instance, 0]);
    let device = e.call(ram, spec::REQUEST_DEVICE, &[adapter, 0]);
    assert!(instance != 0 && adapter != 0 && device != 0);
    assert!(e.refusals().is_empty());
    Some((e, instance, device))
}

// ---- SPIR-V, by hand ----

fn op(code: u32, operands: &[u32]) -> Vec<u32> {
    let mut words = vec![(operands.len() as u32 + 1) << 16 | code];
    words.extend_from_slice(operands);
    words
}

/// An instruction with a string after its first operands.
fn named(code: u32, before: &[u32], name: &str, after: &[u32]) -> Vec<u32> {
    let mut bytes = name.as_bytes().to_vec();
    bytes.resize(bytes.len() / 4 * 4 + 4, 0);
    let text = bytes.chunks(4).map(|c| u32::from_le_bytes(c.try_into().unwrap()));
    op(code, &before.iter().copied().chain(text).chain(after.iter().copied()).collect::<Vec<_>>())
}

fn module(instructions: &[Vec<u32>]) -> Vec<u32> {
    [vec![0x0723_0203, zeus_gpu_abi::spirv::VERSION, 0, 64, 0], op(17, &[1]), op(14, &[0, 1])].iter().chain(instructions).flatten().copied().collect()
}

// Ids every module here has: void, its function type, float, vec4, vec2,
// int, uint, and main with its label.
const VOID: u32 = 1;
const FN: u32 = 2;
const FLOAT: u32 = 3;
const V4: u32 = 4;
const V2: u32 = 5;
const INT: u32 = 6;
const UINT: u32 = 7;
const MAIN: u32 = 8;
const LABEL: u32 = 9;

fn types() -> Vec<Vec<u32>> {
    vec![op(19, &[VOID]), op(33, &[FN, VOID]), op(22, &[FLOAT, 32]), op(23, &[V4, FLOAT, 4]), op(23, &[V2, FLOAT, 2]), op(21, &[INT, 32, 1]), op(21, &[UINT, 32, 0])]
}

fn body(instructions: Vec<Vec<u32>>) -> Vec<Vec<u32>> {
    [vec![op(54, &[VOID, MAIN, 0, FN]), op(248, &[LABEL])], instructions, vec![op(253, &[]), op(56, &[])]].concat()
}

/// A vertex shader: `position = vec4(in at location 0, 0, 1)`.
fn vertex_shader() -> Vec<u32> {
    let (at, position, p_in, p_out, zero, one) = (10, 11, 12, 13, 14, 15);
    let head = vec![named(15, &[0, MAIN], "main", &[at, position]), op(71, &[at, 30, 0]), op(71, &[position, 11, 0])];
    let globals = vec![
        op(32, &[p_in, 1, V2]),
        op(32, &[p_out, 3, V4]),
        op(59, &[p_in, at, 1]),
        op(59, &[p_out, position, 3]),
        op(43, &[FLOAT, zero, 0f32.to_bits()]),
        op(43, &[FLOAT, one, 1f32.to_bits()]),
    ];
    let code = body(vec![op(61, &[V2, 20, at]), op(81, &[FLOAT, 21, 20, 0]), op(81, &[FLOAT, 22, 20, 1]), op(80, &[V4, 23, 21, 22, zero, one]), op(62, &[position, 23])]);
    module(&[head, types(), globals, code].concat())
}

#[derive(Clone, Copy, Debug)]
enum Fragment {
    Colour,
    Demote,
    Terminate,
}

/// Load a vec4 at group 0, binding 3. Discard or write the colour.
fn fragment_shader(mode: Fragment) -> Vec<u32> {
    let (colour, block_type, block, p_block, p_member, p_out, zero) = (10, 11, 12, 13, 14, 15, 16);
    let head = vec![
        named(15, &[4, MAIN], "main", &[colour, block]),
        op(16, &[MAIN, 7]),
        op(71, &[colour, 30, 0]),
        op(71, &[block_type, 2]),
        op(72, &[block_type, 0, 35, 0]),
        op(71, &[block, 34, 0]),
        op(71, &[block, 33, 3]),
    ];
    let globals = vec![
        op(30, &[block_type, V4]),
        op(32, &[p_block, 2, block_type]),
        op(59, &[p_block, block, 2]),
        op(43, &[INT, zero, 0]),
        op(32, &[p_member, 2, V4]),
        op(32, &[p_out, 3, V4]),
        op(59, &[p_out, colour, 3]),
    ];
    let mut code = vec![op(54, &[VOID, MAIN, 0, FN]), op(248, &[LABEL]), op(65, &[p_member, 20, block, zero]), op(61, &[V4, 21, 20])];
    match mode {
        Fragment::Terminate => code.push(op(4416, &[])), // OpTerminateInvocation
        Fragment::Demote | Fragment::Colour => {
            if matches!(mode, Fragment::Demote) {
                code.push(op(5380, &[])); // OpDemoteToHelperInvocation suppresses the next store
            }
            code.extend([op(62, &[colour, 21]), op(253, &[])]);
        }
    }
    code.push(op(56, &[]));
    let mut words = module(&[head, types(), globals, code].concat());
    if matches!(mode, Fragment::Demote) {
        words.splice(5..5, op(17, &[5379])); // OpCapability DemoteToHelperInvocation
    }
    words
}

/// A compute shader of a 2x1x1 workgroup: stores 42 in the uint of a
/// storage buffer at binding 1 of group 0.
fn compute_shader() -> Vec<u32> {
    let (block_type, block, p_block, p_member, zero, answer) = (10, 11, 12, 13, 14, 15);
    let head = vec![
        named(15, &[5, MAIN], "main", &[block]),
        op(16, &[MAIN, 17, 2, 1, 1]),
        op(71, &[block_type, 2]),
        op(72, &[block_type, 0, 35, 0]),
        op(71, &[block, 34, 0]),
        op(71, &[block, 33, 1]),
    ];
    let globals = vec![
        op(30, &[block_type, UINT]),
        op(32, &[p_block, 12, block_type]),
        op(59, &[p_block, block, 12]),
        op(43, &[INT, zero, 0]),
        op(43, &[UINT, answer, 42]),
        op(32, &[p_member, 12, UINT]),
    ];
    let code = body(vec![op(65, &[p_member, 20, block, zero]), op(62, &[20, answer])]);
    module(&[head, types(), globals, code].concat())
}

/// A fragment shader that compares a depth: a texture at binding 0 of
/// group 1 and a sampler at binding 2, and a write-only storage image of
/// RGBA8 at binding 5 that it does not use.
fn shadow_shader() -> Vec<u32> {
    let (colour, image_type, sampler_type, both_type, texture, sampler, p_image, p_sampler, p_out, half, uv, storage_type, p_storage, storage) =
        (10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23);
    let head = vec![
        named(15, &[4, MAIN], "main", &[colour, texture, sampler]),
        op(16, &[MAIN, 7]),
        op(71, &[colour, 30, 0]),
        op(71, &[texture, 34, 1]),
        op(71, &[texture, 33, 0]),
        op(71, &[sampler, 34, 1]),
        op(71, &[sampler, 33, 2]),
        op(71, &[storage, 34, 1]),
        op(71, &[storage, 33, 5]),
        op(71, &[storage, 25]),
    ];
    let globals = vec![
        op(25, &[image_type, FLOAT, 1, 0, 0, 0, 1, 0]),
        op(26, &[sampler_type]),
        op(27, &[both_type, image_type]),
        op(25, &[storage_type, FLOAT, 1, 0, 0, 0, 2, 4]),
        op(32, &[p_image, 0, image_type]),
        op(32, &[p_sampler, 0, sampler_type]),
        op(32, &[p_storage, 0, storage_type]),
        op(32, &[p_out, 3, V4]),
        op(59, &[p_image, texture, 0]),
        op(59, &[p_sampler, sampler, 0]),
        op(59, &[p_storage, storage, 0]),
        op(59, &[p_out, colour, 3]),
        op(43, &[FLOAT, half, 0.5f32.to_bits()]),
        op(44, &[V2, uv, half, half]),
    ];
    let code = body(vec![
        op(61, &[image_type, 30, texture]),
        op(61, &[sampler_type, 31, sampler]),
        op(86, &[both_type, 32, 30, 31]),
        op(89, &[FLOAT, 33, 32, uv, half]),
        op(80, &[V4, 34, 33, 33, 33, 33]),
        op(62, &[colour, 34]),
    ]);
    module(&[head, types(), globals, code].concat())
}

/// A fragment shader that gives a texture of three dimensions, at binding 0
/// of group 0, to a function of its own.
fn passed_texture_shader() -> Vec<u32> {
    let (colour, image_type, p_image, texture, p_out, helper_type, helper, parameter, helper_label, one, white) = (10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20);
    let head = vec![named(15, &[4, MAIN], "main", &[colour, texture]), op(16, &[MAIN, 7]), op(71, &[colour, 30, 0]), op(71, &[texture, 34, 0]), op(71, &[texture, 33, 0])];
    let globals = vec![
        op(25, &[image_type, FLOAT, 2, 0, 0, 0, 1, 0]),
        op(32, &[p_image, 0, image_type]),
        op(32, &[p_out, 3, V4]),
        op(33, &[helper_type, VOID, p_image]),
        op(59, &[p_image, texture, 0]),
        op(59, &[p_out, colour, 3]),
        op(43, &[FLOAT, one, 1f32.to_bits()]),
        op(44, &[V4, white, one, one, one, one]),
    ];
    let code = [
        body(vec![op(57, &[VOID, 30, helper, texture]), op(62, &[colour, white])]),
        vec![op(54, &[VOID, helper, 0, helper_type]), op(55, &[p_image, parameter]), op(248, &[helper_label]), op(253, &[]), op(56, &[])],
    ]
    .concat();
    module(&[head, types(), globals, code].concat())
}

/// A fragment shader whose colour is a vec4 of immediates (a push constant block).
fn immediates_shader() -> Vec<u32> {
    let (colour, block_type, block, p_block, p_member, p_out, zero) = (10, 11, 12, 13, 14, 15, 16);
    let head = vec![named(15, &[4, MAIN], "main", &[colour, block]), op(16, &[MAIN, 7]), op(71, &[colour, 30, 0]), op(71, &[block_type, 2]), op(72, &[block_type, 0, 35, 0])];
    let globals = vec![
        op(30, &[block_type, V4]),
        op(32, &[p_block, 9, block_type]),
        op(59, &[p_block, block, 9]),
        op(43, &[INT, zero, 0]),
        op(32, &[p_member, 9, V4]),
        op(32, &[p_out, 3, V4]),
        op(59, &[p_out, colour, 3]),
    ];
    let code = body(vec![op(65, &[p_member, 20, block, zero]), op(61, &[V4, 21, 20]), op(62, &[colour, 21])]);
    module(&[head, types(), globals, code].concat())
}

/// For a look with Khronos' tools: `ZEUS_SPIRV_OUT=dir cargo test`, then
/// `spirv-val --target-env vulkan1.3` on each file.
#[test]
fn the_shaders_here_can_be_written_out() {
    let Ok(dir) = std::env::var("ZEUS_SPIRV_OUT") else { return };
    for (name, words) in [
        ("vertex", vertex_shader()), ("fragment", fragment_shader(Fragment::Colour)),
        ("demote", fragment_shader(Fragment::Demote)), ("terminate", fragment_shader(Fragment::Terminate)),
        ("compute", compute_shader()), ("shadow", shadow_shader()),
        ("passed", passed_texture_shader()), ("immediates", immediates_shader()),
    ] {
        std::fs::write(format!("{dir}/{name}.spv"), words_bytes(&words)).unwrap();
    }
}

// ---- The reader ----

#[test]
fn a_module_is_read_for_its_entry_points_and_bindings() {
    let vertex = spirv::read(&vertex_shader()).unwrap();
    let e = &vertex.entries[0];
    assert_eq!((e.stage, e.name.as_str(), e.inputs.as_slice()), (spirv::Stage::Vertex, "main", &[0][..]));
    assert!(vertex.bound.is_empty());

    let words = fragment_shader(Fragment::Colour);
    let fragment = spirv::read(&words).unwrap();
    let b = &fragment.bound[0];
    assert_eq!((b.group, b.binding, b.kind, words[b.at], words[b.at - 1]), (0, 3, spirv::Kind::Uniform, 3, 33));
    assert!(fragment.entries[0].uses.contains(&b.var) && fragment.entries[0].stage == spirv::Stage::Fragment);
    assert_eq!(b.auto.clone().unwrap().buffer, [abi::enums::buffer_binding_type::UNIFORM, 0]);

    let compute = spirv::read(&compute_shader()).unwrap();
    assert_eq!((compute.entries[0].stage, compute.entries[0].workgroup_size), (spirv::Stage::Compute, [2, 1, 1]));
    assert_eq!(compute.bound[0].auto.clone().unwrap().buffer[0], abi::enums::buffer_binding_type::STORAGE);

    // What is compared against a depth is a depth texture and a
    // comparison sampler; what no entry point uses is in no layout.
    let shadow = spirv::read(&shadow_shader()).unwrap();
    let auto = |binding: u32| shadow.bound.iter().find(|b| b.binding == binding).unwrap().auto.clone().unwrap();
    use abi::enums::{sampler_binding_type, storage_texture_access, texture_format, texture_sample_type, texture_view_dimension};
    assert_eq!(auto(0).texture, [texture_sample_type::DEPTH, texture_view_dimension::_2D, 0]);
    assert_eq!(auto(2).sampler, sampler_binding_type::COMPARISON);
    assert_eq!(auto(5).storage, [storage_texture_access::WRITE_ONLY, texture_format::RGBA8_UNORM, texture_view_dimension::_2D]);
    let used: Vec<u32> = shadow.bound.iter().filter(|b| shadow.entries[0].uses.contains(&b.var)).map(|b| b.binding).collect();
    assert_eq!(used, [0, 2]);
}

#[test]
fn what_is_outside_the_profile_is_refused() {
    let good = vertex_shader();
    assert!(spirv::read(&good[..3]).is_err());
    assert!(spirv::read(&good[..good.len() - 3]).is_err());
    let mut older = good.clone();
    older[1] = 0x0001_0500;
    assert!(spirv::read(&older).unwrap_err().contains("SPIR-V 1.5"));
    let mut compute = compute_shader();
    let mode = compute.iter().position(|&word| word == (6 << 16 | 16)).unwrap();
    compute[mode] = 6 << 16 | 331;
    compute[mode + 2] = 38;
    assert!(zeus_gpu_abi::spirv::visit(&compute, |_, _, _| {}).unwrap_err().contains("LocalSizeId"));
    let mut specialized = compute_shader();
    specialized.extend(op(71, &[45, 11, 25])); // BuiltIn WorkgroupSize
    specialized.extend(op(51, &[44, 45, 46, 47, 48])); // OpSpecConstantComposite
    assert!(zeus_gpu_abi::spirv::visit(&specialized, |_, _, _| {}).unwrap_err().contains("specialized WorkgroupSize"));
    // A binding given through a decoration group is one reflection would miss.
    for group in [op(73, &[90]), op(74, &[90, 91]), op(75, &[90, 91, 0])] {
        let mut grouped = good.clone();
        grouped.extend(group);
        assert!(zeus_gpu_abi::spirv::visit(&grouped, |_, _, _| {}).unwrap_err().contains("decoration group"));
    }
    let mut geometry = good.clone();
    geometry[6] = 2;
    assert!(spirv::read(&geometry).is_err());
    // Nothing read of any words panics.
    for cut in 0..good.len() {
        let _ = spirv::read(&good[..cut]);
        let mut wrong = good.clone();
        wrong[cut] = !wrong[cut];
        let _ = spirv::read(&wrong);
    }
}

#[test]
fn the_hash_is_xxh64() {
    assert_eq!(source_hash(b""), 0xEF46_DB37_51D8_E999);
    assert_eq!(source_hash(b"abc"), 0x44BC_2CF5_AD77_0999);
    assert_eq!(source_hash(b"Nobody inspects the spammish repetition"), 0xFBCE_A83C_8A37_8BF1);
}

// ---- The calls ----

fn shader_module(e: &mut Engine, ram: &Ram, device: u64, words: &[u32], s_type: u32) -> u64 {
    let code = ram.bytes(&words_bytes(words));
    let source = ram.put(abi::ShaderSourceSPIRV { chain: ChainedStruct { next: 0, s_type }, code_size: words.len() as u32, code: code as u32 });
    let desc = ram.put(abi::ShaderModuleDescriptor { next_in_chain: source as u32, ..Default::default() });
    e.call(ram, call::DEVICE_CREATE_SHADER_MODULE, &[device, desc])
}

fn buffer(e: &mut Engine, ram: &Ram, device: u64, usage: u64, bytes: &[u8]) -> u64 {
    let desc = ram.put(abi::BufferDescriptor { usage: usage | flags::buffer_usage::COPY_DST, size: bytes.len() as u64, ..Default::default() });
    let buffer = e.call(ram, call::DEVICE_CREATE_BUFFER, &[device, desc]);
    let queue = e.call(ram, call::DEVICE_GET_QUEUE, &[device]);
    e.call(ram, call::QUEUE_WRITE_BUFFER, &[queue, buffer, 0, ram.bytes(bytes), bytes.len() as u64]);
    buffer
}

/// A bind group layout of one buffer, and a pipeline layout of it.
fn layouts(e: &mut Engine, ram: &Ram, device: u64, binding: u32, visibility: u64, type_: u32) -> (u64, u64) {
    let entry = ram.put(abi::BindGroupLayoutEntry { binding, visibility, buffer: abi::BufferBindingLayout { type_, ..Default::default() }, ..Default::default() });
    let desc = ram.put(abi::BindGroupLayoutDescriptor { entry_count: 1, entries: entry as u32, ..Default::default() });
    let group = e.call(ram, call::DEVICE_CREATE_BIND_GROUP_LAYOUT, &[device, desc]);
    let desc = ram.put(abi::PipelineLayoutDescriptor { bind_group_layout_count: 1, bind_group_layouts: ram.put(group as u32) as u32, ..Default::default() });
    (group, e.call(ram, call::DEVICE_CREATE_PIPELINE_LAYOUT, &[device, desc]))
}

fn bind_group(e: &mut Engine, ram: &Ram, device: u64, layout: u64, binding: u32, buffer: u64) -> u64 {
    let entry = ram.put(abi::BindGroupEntry { binding, buffer: buffer as u32, size: u64::MAX, ..Default::default() });
    let desc = ram.put(abi::BindGroupDescriptor { layout: layout as u32, entry_count: 1, entries: entry as u32, ..Default::default() });
    e.call(ram, call::DEVICE_CREATE_BIND_GROUP, &[device, desc])
}

fn pipeline_result(e: &mut Engine, memory: &Ram, op: u32, device: u64, desc: u64) -> Result<u64, String> {
    let future = e.call(memory, op, &[device, desc]);
    assert_ne!(future, 0);
    let start = std::time::Instant::now();
    loop {
        e.collect_pipelines();
        let mut events = e.events.lock().unwrap();
        if let Some(i) = events.iter().position(|v| v.future == future) {
            let event = events.remove(i).unwrap();
            return if event.status == 1 { Ok(event.device) } else { Err(event.message) };
        }
        drop(events);
        assert!(start.elapsed().as_secs() < 10);
        std::thread::yield_now();
    }
}

fn render_pipeline(e: &mut Engine, ram: &Ram, device: u64, layout: u64, mode: Fragment) -> Result<u64, String> {
    render_pipeline_of(e, ram, device, layout, &fragment_shader(mode))
}

fn render_pipeline_of(e: &mut Engine, ram: &Ram, device: u64, layout: u64, fragment: &[u32]) -> Result<u64, String> {
    let vertex = shader_module(e, ram, device, &vertex_shader(), abi::enums::s_type::SHADER_SOURCE_SPIRV);
    let fragment = shader_module(e, ram, device, fragment, abi::enums::s_type::SHADER_SOURCE_SPIRV);
    let attribute = ram.put(abi::VertexAttribute { format: abi::enums::vertex_format::FLOAT32X2, ..Default::default() });
    let buffers = ram.put(abi::VertexBufferLayout { step_mode: 1, array_stride: 8, attribute_count: 1, attributes: attribute as u32, ..Default::default() });
    let target = ram.put(abi::ColorTargetState { format: abi::enums::texture_format::RGBA8_UNORM, write_mask: 15, ..Default::default() });
    let fragment = ram.put(abi::FragmentState { module: fragment as u32, entry_point: StringView::INIT, target_count: 1, targets: target as u32, ..Default::default() });
    let desc = ram.put(abi::RenderPipelineDescriptor {
        layout: layout as u32,
        vertex: abi::VertexState { module: vertex as u32, entry_point: StringView::INIT, buffer_count: 1, buffers: buffers as u32, ..Default::default() },
        primitive: abi::PrimitiveState { topology: abi::enums::primitive_topology::TRIANGLE_LIST, ..Default::default() },
        multisample: abi::MultisampleState { count: 1, mask: u32::MAX, ..Default::default() },
        fragment: fragment as u32,
        ..Default::default()
    });
    pipeline_result(e, ram, spec::RENDER_ASYNC, device, desc)
}

/// A frame of 8 by 4: cleared to blue, then one triangle over all of it
/// in the colour of a uniform block (magenta). What the host is given.
fn frame(e: &mut Engine, ram: &Ram, instance: u64, device: u64, automatic: bool, mode: Fragment) -> (u32, u32, Vec<u8>) {
    let fragment = flags::shader_stage::FRAGMENT;
    let (group_layout, layout) = if automatic { (0, 0) } else { layouts(e, ram, device, 3, fragment, abi::enums::buffer_binding_type::UNIFORM) };
    let pipeline = render_pipeline(e, ram, device, layout, mode).unwrap();
    let group_layout = if automatic { e.call(ram, call::RENDER_PIPELINE_GET_BIND_GROUP_LAYOUT, &[pipeline, 0]) } else { group_layout };
    let floats = |v: &[f32]| v.iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<u8>>();
    let tint = buffer(e, ram, device, flags::buffer_usage::UNIFORM, &floats(&[1.0, 0.0, 1.0, 1.0]));
    let corners = buffer(e, ram, device, flags::buffer_usage::VERTEX, &floats(&[-1.0, -1.0, 3.0, -1.0, -1.0, 3.0]));
    let group = bind_group(e, ram, device, group_layout, 3, tint);

    let surface = e.call(ram, call::INSTANCE_CREATE_SURFACE, &[instance, 0]);
    assert_eq!(e.take_frame(), None);
    let config = ram.put(abi::SurfaceConfiguration { device: device as u32, format: abi::enums::texture_format::RGBA8_UNORM, width: 8, height: 4, ..Default::default() });
    e.call(ram, call::SURFACE_CONFIGURE, &[surface, config]);
    let current = ram.put(abi::SurfaceTexture::default());
    e.call(ram, call::SURFACE_GET_CURRENT_TEXTURE, &[surface, current]);
    let current: abi::SurfaceTexture = ram.get(current);
    assert_eq!(current.status, abi::enums::surface_get_current_texture_status::SUCCESS_OPTIMAL);
    // The surface's texture is the console's to end: a game that destroys
    // it (and with it a picture the console may be opening) still draws on it.
    e.call(ram, call::TEXTURE_DESTROY, &[u64::from(current.texture)]);
    let view = e.call(ram, call::TEXTURE_CREATE_VIEW, &[u64::from(current.texture), 0]);

    let attachment = ram.put(abi::RenderPassColorAttachment {
        view: view as u32,
        depth_slice: u32::MAX,
        load_op: abi::enums::load_op::CLEAR,
        store_op: abi::enums::store_op::STORE,
        clear_value: abi::Color { r: 0.0, g: 0.0, b: 1.0, a: 1.0 },
        ..Default::default()
    });
    let pass = ram.put(abi::RenderPassDescriptor { color_attachment_count: 1, color_attachments: attachment as u32, ..Default::default() });
    let encoder = e.call(ram, call::DEVICE_CREATE_COMMAND_ENCODER, &[device, 0]);
    let pass = e.call(ram, call::COMMAND_ENCODER_BEGIN_RENDER_PASS, &[encoder, pass]);
    e.call(ram, call::RENDER_PASS_ENCODER_SET_PIPELINE, &[pass, pipeline]);
    e.call(ram, call::RENDER_PASS_ENCODER_SET_BIND_GROUP, &[pass, 0, group, 0, 0]);
    e.call(ram, call::RENDER_PASS_ENCODER_SET_VERTEX_BUFFER, &[pass, 0, corners, 0, u64::MAX]);
    e.call(ram, call::RENDER_PASS_ENCODER_DRAW, &[pass, 3, 1, 0, 0]);
    e.call(ram, call::RENDER_PASS_ENCODER_END, &[pass]);
    let commands = e.call(ram, call::COMMAND_ENCODER_FINISH, &[encoder, 0]);
    let queue = e.call(ram, call::DEVICE_GET_QUEUE, &[device]);
    e.call(ram, call::QUEUE_SUBMIT, &[queue, 1, ram.put(commands as u32)]);
    // Not the host's until presented, and then once.
    assert_eq!(e.take_frame(), None);
    assert_eq!(e.call(ram, call::SURFACE_PRESENT, &[surface]), STATUS_SUCCESS);
    let taken = e.take_frame().unwrap();
    assert_eq!(e.take_frame(), None);
    assert_eq!((e.refusals(), events(e, ram)), (vec![], vec![]));
    taken
}

fn wait_for_event(e: &mut Engine, ram: &Ram, at: u64) {
    let start = std::time::Instant::now();
    while e.call(ram, spec::EVENTS, &[at, 1, 0]) == 0 {
        assert!(start.elapsed().as_secs() < 10);
        std::thread::yield_now();
    }
}

#[test]
fn a_full_readback_ring_preserves_color_order_across_reconfiguration() {
    let ram = Ram::new();
    let Some((mut e, _, _)) = engine(&ram) else { return };
    let configure = |e: &mut Engine| {
        let texture = e.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: 3, height: 2, depth_or_array_layers: 1 },
            dimension: wgpu::TextureDimension::D2,
            mip_level_count: 1,
            sample_count: 1,
            format: wgpu::TextureFormat::Rgba8Unorm,
            view_formats: &[],
            usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
            texture_binding_view_dimension: None,
        });
        e.surface.install(screen::Prepared::configure(&e.device, texture));
    };
    configure(&mut e);
    for value in 1..=4 {
        let t = e.surface.texture.as_ref().unwrap();
        e.queue.write_texture(
            t.as_image_copy(),
            &[value; 24],
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(12), rows_per_image: None },
            t.size(),
        );
        assert!(e.surface.present(&e.device, &e.queue));
        if value == 3 {
            assert!(e.surface_blocked());
            assert!(!e.surface.present(&e.device, &e.queue));
            assert_eq!(e.surface.unconfigure(0), 0);
            configure(&mut e);
        }
    }
    for value in 1..=4 {
        assert_eq!(e.take_frame().unwrap(), (3, 2, vec![value; 24]));
    }
    assert_eq!(e.pending_pictures(), 0);
}

#[test]
fn destroying_a_device_delivers_loss_only_once() {
    let ram = Ram::new();
    let Some((mut e, _, device)) = engine(&ram) else { return };
    for _ in 0..2 {
        e.call(&ram, call::DEVICE_DESTROY, &[device]);
    }
    let got = events(&mut e, &ram);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].0, spec::EVENT_DEVICE_LOST);
}

/// The events waiting, as (kind, error type, message).
fn events(e: &mut Engine, ram: &Ram) -> Vec<(u32, u32, String)> {
    let at = END - 8 * spec::EVENT_BYTES as u64;
    let count = e.call(ram, spec::EVENTS, &[at, 8, 0]);
    (0..count)
        .map(|i| {
            let r = ram.read(at + i * spec::EVENT_BYTES as u64, spec::EVENT_BYTES as usize).unwrap();
            let u32_at = |o: u32| u32::from_le_bytes(r[o as usize..][..4].try_into().unwrap());
            let message = &r[spec::EVENT_MESSAGE as usize..][..u32_at(spec::EVENT_LENGTH) as usize];
            (u32_at(spec::EVENT_KIND), u32_at(spec::EVENT_ERROR), String::from_utf8_lossy(message).into_owned())
        })
        .collect()
}

const MAGENTA: [u8; 4] = [255, 0, 255, 255];

#[test]
fn a_frame_is_drawn_presented_and_taken_with_either_layout() {
    for automatic in [false, true] {
        let ram = Ram::new();
        let Some((mut e, instance, device)) = engine(&ram) else { return };
        let (width, height, rgba) = frame(&mut e, &ram, instance, device, automatic, Fragment::Colour);
        assert_eq!((width, height, rgba.len()), (8, 4, 8 * 4 * 4));
        assert!(rgba.chunks(4).all(|texel| texel == MAGENTA), "automatic {automatic}: {:?}", &rgba[..8]);
        assert!(e.vram_held() >= 8 * 4 * 4 + 16 + 24);
    }
}

#[test]
fn discarded_fragments_leave_the_clear_colour_intact() {
    for mode in [Fragment::Demote, Fragment::Terminate] {
        let ram = Ram::new();
        let Some((mut e, instance, device)) = engine(&ram) else { return };
        e.prepare_shader(&words_bytes(&fragment_shader(mode))).unwrap();
        let (_, _, rgba) = frame(&mut e, &ram, instance, device, true, mode);
        assert_eq!(rgba, [0, 0, 255, 255].repeat(8 * 4), "{mode:?}");
    }
}

#[test]
fn what_a_cartridge_lists_is_made_before_it_starts() {
    let ram = Ram::new();
    let Some((mut e, instance, device)) = engine(&ram) else { return };
    // Not in a list: made while it runs, and counted. The same again is not.
    frame(&mut e, &ram, instance, device, true, Fragment::Colour);
    assert_eq!(e.undeclared_pipelines(), 1);
    render_pipeline(&mut e, &ram, device, 0, Fragment::Colour).unwrap();
    assert_eq!(e.undeclared_pipelines(), 1);
    let (list, cache) = (e.pipeline_list(), e.pipeline_cache_data());
    assert!(cache.is_none());

    // The next run, with its shaders and that list: none is.
    let ram = Ram::new();
    let (mut e, instance, device) = engine(&ram).unwrap();
    e.set_pipeline_cache(None);
    let shaders = [words_bytes(&vertex_shader()), words_bytes(&fragment_shader(Fragment::Colour)), b"junk".to_vec()];
    let wrong = e.prepare_shaders(&shaders, |_| {});
    assert!(wrong.len() == 1 && wrong[0].starts_with("shader 2: "), "{wrong:?}");
    assert_eq!(e.prepare_pipelines(&list, |_, _| {}), 1);
    assert!(frame(&mut e, &ram, instance, device, true, Fragment::Colour).2.chunks(4).all(|texel| texel == MAGENTA));
    assert_eq!(e.undeclared_pipelines(), 0);
    assert_eq!(e.pipeline_list(), list);
    // A list of pipelines whose shaders it has not makes none.
    let mut e = Engine::new(true).unwrap();
    assert_eq!(e.prepare_pipelines(&list, |_, _| {}), 0);
}

#[test]
fn a_compute_shader_with_the_layout_it_implies_writes_its_buffer() {
    let ram = Ram::new();
    let Some((mut e, _, device)) = engine(&ram) else { return };
    let module = shader_module(&mut e, &ram, device, &compute_shader(), abi::enums::s_type::SHADER_SOURCE_SPIRV);
    let desc = ram.put(abi::ComputePipelineDescriptor {
        compute: abi::ComputeState { module: module as u32, entry_point: StringView::INIT, ..Default::default() },
        ..Default::default()
    });
    let pipeline = pipeline_result(&mut e, &ram, spec::COMPUTE_ASYNC, device, desc).unwrap();
    let layout = e.call(&ram, call::COMPUTE_PIPELINE_GET_BIND_GROUP_LAYOUT, &[pipeline, 0]);
    let storage = buffer(&mut e, &ram, device, flags::buffer_usage::STORAGE | flags::buffer_usage::COPY_SRC, &[0; 4]);
    let group = bind_group(&mut e, &ram, device, layout, 1, storage);
    let read = buffer(&mut e, &ram, device, flags::buffer_usage::MAP_READ, &[0; 4]);

    let encoder = e.call(&ram, call::DEVICE_CREATE_COMMAND_ENCODER, &[device, 0]);
    let pass = e.call(&ram, call::COMMAND_ENCODER_BEGIN_COMPUTE_PASS, &[encoder, 0]);
    e.call(&ram, call::COMPUTE_PASS_ENCODER_SET_PIPELINE, &[pass, pipeline]);
    e.call(&ram, call::COMPUTE_PASS_ENCODER_SET_BIND_GROUP, &[pass, 0, group, 0, 0]);
    e.call(&ram, call::COMPUTE_PASS_ENCODER_DISPATCH_WORKGROUPS, &[pass, 1, 1, 1]);
    e.call(&ram, call::COMPUTE_PASS_ENCODER_END, &[pass]);
    e.call(&ram, call::COMMAND_ENCODER_COPY_BUFFER_TO_BUFFER, &[encoder, storage, 0, read, 0, 4]);
    let commands = e.call(&ram, call::COMMAND_ENCODER_FINISH, &[encoder, 0]);
    let queue = e.call(&ram, call::DEVICE_GET_QUEUE, &[device]);
    e.call(&ram, call::QUEUE_SUBMIT, &[queue, 1, ram.put(commands as u32)]);

    // Mapped when the cartridge asks for its events, and read through it.
    let future = e.call(&ram, spec::MAP_ASYNC, &[read, flags::map_mode::READ, 0, 4]);
    assert_ne!(future, 0);
    let at = ram.bytes(&[0; 512]);
    wait_for_event(&mut e, &ram, at);
    assert_eq!(
        (ram.get::<u64>(at), ram.get::<u32>(at + 8), ram.get::<u32>(at + 12)),
        (future, spec::EVENT_MAPPED, abi::enums::map_async_status::SUCCESS)
    );
    let to = ram.put(0u32);
    assert_eq!(e.call(&ram, spec::MAPPED_READ, &[read, 0, 4, to]), STATUS_SUCCESS);
    assert_eq!(ram.get::<u32>(to), 42);
    assert_eq!((e.refusals(), e.undeclared_pipelines()), (vec![], 1));
}

#[test]
fn what_a_shader_uses_and_a_layout_lacks_is_said_and_wgsl_is_refused() {
    let ram = Ram::new();
    let Some((mut e, _, device)) = engine(&ram) else { return };
    // The block at binding 2, where the shader has it at 3; and at 3 as storage.
    for (binding, type_, why) in [(2, abi::enums::buffer_binding_type::UNIFORM, "uses binding 3 of group 0"), (3, abi::enums::buffer_binding_type::STORAGE, "is a uniform buffer")] {
        let (_, layout) = layouts(&mut e, &ram, device, binding, flags::shader_stage::FRAGMENT, type_);
        let message = render_pipeline(&mut e, &ram, device, layout, Fragment::Colour).unwrap_err();
        assert!(message.contains(why), "{message}");
        assert!(e.refusals().is_empty());
    }
    // WGSL's structure, and no source at all.
    assert_eq!(shader_module(&mut e, &ram, device, &vertex_shader(), abi::enums::s_type::SHADER_SOURCE_WGSL), 0);
    let desc = ram.put(abi::ShaderModuleDescriptor::default());
    assert_eq!(e.call(&ram, call::DEVICE_CREATE_SHADER_MODULE, &[device, desc]), 0);
    let refused = e.refusals();
    assert!(refused.len() == 2 && refused.iter().all(|r| r.contains("expected SPIR-V 1.6")), "{refused:?}");
    let mut old = vertex_shader();
    old[1] = 0x0001_0300;
    assert_eq!(shader_module(&mut e, &ram, device, &old, abi::enums::s_type::SHADER_SOURCE_SPIRV), 0);
    assert!(e.refusals()[0].contains("found SPIR-V 1.3"));
    // Only the three shader errors are uncaptured. Pipeline errors go to their futures.
    let told = events(&mut e, &ram);
    assert!(
        told.len() == 3
            && told.iter().all(|t| (t.0, t.1) == (spec::EVENT_ERROR_UNCAPTURED, abi::enums::error_type::VALIDATION)),
        "{told:?}"
    );
    assert_eq!(e.undeclared_pipelines(), 0);
    assert!(e.seen.is_empty() && e.pipelines.is_empty() && e.compute_pipelines.is_empty());
}

/// The shader goes to the driver as it is, so what it says of a binding
/// and what the layout says must be the same thing: nothing later compares.
#[test]
fn a_layout_that_is_not_what_the_shader_reads_is_refused() {
    use abi::enums::{texture_sample_type as sample, texture_view_dimension as dimension};
    // A texture given to a function implies no layout, and still has its shape.
    let passed = spirv::read(&passed_texture_shader()).unwrap();
    let b = &passed.bound[0];
    assert!(b.auto.is_err() && b.passed && passed.entries[0].uses.contains(&b.var));
    assert_eq!(b.shape.unwrap().texture, [sample::FLOAT, dimension::_3D, 0]);
    assert_eq!(spirv::read(&immediates_shader()).unwrap().entries[0].immediate_bytes, 16);
    // An array whose length is computed is of no size the words give.
    let mut computed = compute_shader();
    let function = computed.iter().position(|&word| word == (5 << 16 | 54)).unwrap();
    computed.splice(function..function, [op(52, &[UINT, 40, 128, 15, 15]), op(28, &[41, UINT, 40])].concat());
    let problem = spirv::read(&computed).unwrap_err();
    assert!(problem.contains("array's length"), "{problem}");

    let ram = Ram::new();
    let Some((mut e, _, device)) = engine(&ram) else { return };
    for shader in [passed_texture_shader(), immediates_shader()] {
        e.prepare_shader(&words_bytes(&shader)).unwrap();
    }
    let fragment = flags::shader_stage::FRAGMENT;
    let texture_layout = |e: &mut Engine, view_dimension: u32| {
        let entry = ram.put(abi::BindGroupLayoutEntry {
            binding: 0,
            visibility: fragment,
            texture: abi::TextureBindingLayout { sample_type: sample::FLOAT, view_dimension, ..Default::default() },
            ..Default::default()
        });
        let desc = ram.put(abi::BindGroupLayoutDescriptor { entry_count: 1, entries: entry as u32, ..Default::default() });
        let group = e.call(&ram, call::DEVICE_CREATE_BIND_GROUP_LAYOUT, &[device, desc]);
        let desc = ram.put(abi::PipelineLayoutDescriptor { bind_group_layout_count: 1, bind_group_layouts: ram.put(group as u32) as u32, ..Default::default() });
        e.call(&ram, call::DEVICE_CREATE_PIPELINE_LAYOUT, &[device, desc])
    };
    let plane = texture_layout(&mut e, dimension::_2D);
    let message = render_pipeline_of(&mut e, &ram, device, plane, &passed_texture_shader()).unwrap_err();
    assert!(message.contains("the texture's dimension"), "{message}");
    let volume = texture_layout(&mut e, dimension::_3D);
    render_pipeline_of(&mut e, &ram, device, volume, &passed_texture_shader()).unwrap();
    // A binding the layout shows only to another stage.
    let (_, hidden) = layouts(&mut e, &ram, device, 3, flags::shader_stage::VERTEX, abi::enums::buffer_binding_type::UNIFORM);
    let message = render_pipeline(&mut e, &ram, device, hidden, Fragment::Colour).unwrap_err();
    assert!(message.contains("does not show to that stage"), "{message}");
    // More immediates than the layout has (it has none).
    let (_, none) = layouts(&mut e, &ram, device, 3, fragment, abi::enums::buffer_binding_type::UNIFORM);
    let message = render_pipeline_of(&mut e, &ram, device, none, &immediates_shader()).unwrap_err();
    assert!(message.contains("16 bytes of immediates"), "{message}");
    assert!(e.refusals().is_empty());
}

#[test]
fn a_hash_hit_alone_never_authorizes_a_shader() {
    let ram = Ram::new();
    let Some((mut e, _, device)) = engine(&ram) else { return };
    let kind = abi::enums::s_type::SHADER_SOURCE_SPIRV;
    let mut changed = vertex_shader();
    let key = source_hash(&words_bytes(&changed));
    changed[2] ^= 1;
    assert!(spirv::read(&changed).is_ok());
    assert_eq!(shader_module(&mut e, &ram, device, &changed, kind), 0);
    let bytes = words_bytes(&changed);
    // Place a different declared module under the lookup key.
    let original = e.shaders.remove(&key).unwrap();
    e.shaders.insert(source_hash(&bytes), original);
    assert_eq!(shader_module(&mut e, &ram, device, &changed, kind), 0);
    assert!(e.prepare_shader(&bytes).is_err());
    assert_eq!(e.refusals().len(), 2);
}

#[test]
fn shared_memory_counts_aggregate_pages_and_refunds_releases() {
    struct Budget(Arc<Mutex<u64>>);
    impl SharedBudget for Budget {
        fn take(&self, pages: u64) -> bool {
            let mut left = self.0.lock().unwrap();
            if *left < pages { return false; }
            *left -= pages;
            true
        }
        fn give(&self, pages: u64) { *self.0.lock().unwrap() += pages; }
    }
    let Some((mut e, _, _)) = engine(&Ram::new()) else { return };
    let remaining = Arc::new(Mutex::new(1));
    e.shared_budget = Some(Arc::new(Budget(remaining.clone())));
    e.hold(1).unwrap();
    e.hold(PAGE - 1).unwrap();
    assert!(e.hold(1).is_err());
    assert_eq!(e.vram_held(), PAGE);
    e.give(PAGE - 1);
    assert_eq!(*remaining.lock().unwrap(), 0);
    e.give(1);
    assert_eq!(*remaining.lock().unwrap(), 1);
    e.set_vram_budget(PAGE - 1);
    assert!(e.hold(PAGE).is_err());
    assert_eq!(*remaining.lock().unwrap(), 1);
    e.hold(32).unwrap();
    drop(e);
    assert_eq!(*remaining.lock().unwrap(), 1);
}

#[test]
fn handles_and_pointers_are_checked() {
    let ram = Ram::new();
    let Some((mut e, _, device)) = engine(&ram) else { return };
    let desc = ram.put(abi::BufferDescriptor { usage: flags::buffer_usage::VERTEX, size: 64, ..Default::default() });
    let buffer = e.call(&ram, call::DEVICE_CREATE_BUFFER, &[device, desc]);
    assert!(buffer != 0 && buffer <= u32::MAX as u64);
    // Two references: the first release leaves it.
    e.call(&ram, call::BUFFER_ADD_REF, &[buffer]);
    assert_eq!(e.call(&ram, call::BUFFER_RELEASE, &[buffer]), 0);
    assert_eq!(e.call(&ram, call::BUFFER_GET_SIZE, &[buffer]), 64);
    assert_eq!(e.call(&ram, call::BUFFER_RELEASE, &[buffer]), 1);
    assert!(e.refusals().is_empty());
    // Gone: its number is refused, and still is when the slot is given out again.
    let again = e.call(&ram, call::DEVICE_CREATE_BUFFER, &[device, desc]);
    assert_eq!(again & HANDLE_INDEX, buffer & HANDLE_INDEX, "the slot is used again");
    for wrong in [buffer, 0, 1 << 40, again | 1 << 32, device] {
        assert_eq!(e.call(&ram, call::BUFFER_GET_SIZE, &[wrong]), 0);
    }
    // A descriptor that is no memory, one that runs off its end, a null
    // one; arguments that are not there; a function that is none.
    for at in [0x10, END - 8, 0] {
        assert_eq!(e.call(&ram, call::DEVICE_CREATE_BUFFER, &[device, at]), 0);
    }
    assert_eq!(e.call(&ram, call::DEVICE_CREATE_BUFFER, &[device]), 0);
    assert_eq!(e.call(&ram, 0x999, &[]), 0);
    let refused = e.refusals();
    assert_eq!(refused.len(), 10, "{refused:#?}");
    assert!(refused[4].contains("a device where a buffer is needed") && refused[9].starts_with("function 0x999"), "{refused:#?}");
    assert_eq!(e.call(&ram, call::BUFFER_GET_SIZE, &[again]), 64);
}

#[test]
fn gpu_headroom_accounts_for_prepaid_pages_and_retained_allocations() {
    let budget = 4 * PAGE;
    assert_eq!(remaining_bytes(budget, PAGE, PAGE, Some(0)), 0);
    assert_eq!(remaining_bytes(budget, PAGE + 1, PAGE + 1, Some(0)), PAGE - 1);
    assert_eq!(remaining_bytes(budget, PAGE + 1, PAGE + 1, Some(1)), 2 * PAGE - 1);
    assert_eq!(remaining_bytes(budget, budget - 7, PAGE, Some(2)), 7);
    assert_eq!(remaining_bytes(budget, budget + 1, PAGE, Some(2)), 0);
    assert_eq!(remaining_bytes(budget, PAGE, PAGE, None), 3 * PAGE);
}

#[test]
fn a_released_texture_that_a_view_keeps_is_still_of_the_budget() {
    let ram = Ram::new();
    let Some((mut e, _, device)) = engine(&ram) else { return };
    e.own = 0;
    e.own = e.in_use();
    e.set_vram_budget(8 << 20);
    let desc = ram.put(abi::TextureDescriptor {
        usage: flags::texture_usage::TEXTURE_BINDING,
        dimension: abi::enums::texture_dimension::_2D,
        size: abi::Extent3D { width: 512, height: 512, depth_or_array_layers: 1 },
        format: abi::enums::texture_format::RGBA8_UNORM,
        mip_level_count: 1,
        sample_count: 1,
        ..Default::default()
    });
    // A megabyte each, let go of at once and kept by its view.
    let mut views = Vec::new();
    for _ in 0..64 {
        let texture = e.call(&ram, call::DEVICE_CREATE_TEXTURE, &[device, desc]);
        if texture == 0 {
            break;
        }
        views.push(e.call(&ram, call::TEXTURE_CREATE_VIEW, &[texture, 0]));
        assert_eq!(e.call(&ram, call::TEXTURE_RELEASE, &[texture]), 1);
    }
    assert!((4..=8).contains(&views.len()), "{} textures of a megabyte within 8 MB", views.len());
    assert_eq!(e.vram_held(), 0);
    let [budget, used, available, _, _] = e.allocation_info(u64::MAX);
    assert_eq!(budget, 8 << 20);
    assert!(used > 0 && available < (1 << 20), "retained texture memory {used}, remaining {available}");
    assert!(events(&mut e, &ram).iter().any(|told| told.2.contains("out of GPU memory")));
    // With the views gone the memory is, and there is room again.
    for view in views {
        e.call(&ram, call::TEXTURE_VIEW_RELEASE, &[view]);
    }
    assert_ne!(e.call(&ram, call::DEVICE_CREATE_TEXTURE, &[device, desc]), 0);
}

#[test]
fn a_cartridge_holds_no_more_of_the_gpus_memory_than_its_budget() {
    let ram = Ram::new();
    let Some((mut e, _, device)) = engine(&ram) else { return };
    assert!(e.vram_total().is_some_and(|bytes| bytes >= 64 << 20));
    e.set_vram_budget(1 << 20);
    let desc = |size: u64| ram.put(abi::BufferDescriptor { usage: flags::buffer_usage::VERTEX, size, ..Default::default() });
    let small = e.call(&ram, call::DEVICE_CREATE_BUFFER, &[device, desc(768 << 10)]);
    assert!(small != 0 && e.vram_held() == 768 << 10);
    // Past the budget: no buffer, and WebGPU's out-of-memory error.
    assert_eq!(e.call(&ram, call::DEVICE_CREATE_BUFFER, &[device, desc(512 << 10)]), 0);
    let told = events(&mut e, &ram);
    assert!(told.len() == 1 && told[0].1 == abi::enums::error_type::OUT_OF_MEMORY && told[0].2.contains("out of GPU memory"), "{told:?}");
    assert_eq!((e.vram_held(), e.refusals().len()), (768 << 10, 1));
    // A texture is held with its levels, and what is destroyed or released is given back.
    let texture = ram.put(abi::TextureDescriptor {
        usage: flags::texture_usage::TEXTURE_BINDING,
        dimension: abi::enums::texture_dimension::_2D,
        size: abi::Extent3D { width: 64, height: 64, depth_or_array_layers: 1 },
        format: abi::enums::texture_format::RGBA8_UNORM,
        mip_level_count: 2,
        sample_count: 1,
        ..Default::default()
    });
    let texture = e.call(&ram, call::DEVICE_CREATE_TEXTURE, &[device, texture]);
    assert_eq!(e.vram_held(), (768 << 10) + (64 * 64 + 32 * 32) * 4);
    // It says what it was made with.
    assert_eq!(e.call(&ram, call::TEXTURE_GET_FORMAT, &[texture]), abi::enums::texture_format::RGBA8_UNORM as u64);
    assert_eq!(e.call(&ram, call::TEXTURE_GET_DIMENSION, &[texture]), abi::enums::texture_dimension::_2D as u64);
    assert_eq!(e.call(&ram, call::TEXTURE_GET_USAGE, &[texture]), flags::texture_usage::TEXTURE_BINDING);
    assert_eq!(e.call(&ram, call::BUFFER_GET_USAGE, &[small]), flags::buffer_usage::VERTEX);
    e.call(&ram, call::TEXTURE_DESTROY, &[texture]);
    e.call(&ram, call::BUFFER_RELEASE, &[small]);
    assert_eq!(e.vram_held(), 0);
    assert_ne!(e.call(&ram, call::DEVICE_CREATE_BUFFER, &[device, desc(512 << 10)]), 0);
    // What the host's library will not make holds nothing.
    let unusable = ram.put(abi::BufferDescriptor { usage: flags::buffer_usage::MAP_READ | flags::buffer_usage::MAP_WRITE, size: 64, ..Default::default() });
    e.call(&ram, call::DEVICE_CREATE_BUFFER, &[device, unusable]);
    assert_eq!((e.vram_held(), e.refusals().len()), (512 << 10, 0));
}

#[test]
fn work_completion_goes_to_the_requesting_rank_on_a_shared_queue() {
    let first = Ram::new();
    let Some((mut e, _, device)) = engine(&first) else { return };
    let mut second = Ram::new();
    second.2 = 63;
    let future = e.call(&second, spec::WORK_DONE, &[device]);
    assert_ne!(future, 0);
    assert_eq!(e.call(&first, spec::EVENTS, &[BASE, 1, 1]), 0);
    wait_for_event(&mut e, &second, BASE);
    assert_eq!(second.read(BASE, 8).unwrap(), future.to_le_bytes());
}

#[test]
fn preparing_a_surface_preserves_the_active_generation_until_commit() {
    let ram = Ram::new();
    let Some((mut e, instance, device)) = engine(&ram) else {
        return;
    };
    let surface = e.call(&ram, call::INSTANCE_CREATE_SURFACE, &[instance, 0]);
    let config = |width| {
        ram.put(abi::SurfaceConfiguration {
            device: device as u32,
            format: abi::enums::texture_format::RGBA8_UNORM,
            width,
            height: 4,
            ..Default::default()
        })
    };
    e.call(&ram, call::SURFACE_CONFIGURE, &[surface, config(8)]);
    let held = e.surface_held;
    let (tx, rx) = std::sync::mpsc::channel();
    e.set_vram_budget(held);
    assert_eq!(e.begin_resize(&ram, surface, config(16), &tx), Err(1));
    assert!(!e.out_of_memory);
    assert_eq!(e.surface.texture.as_ref().unwrap().width(), 8);
    e.set_vram_budget(u64::MAX);
    let id = e.begin_resize(&ram, surface, config(16), &tx).unwrap();
    assert_eq!(e.begin_resize(&ram, surface, config(20), &tx), Err(7));
    assert!(e.vram_held() > held);
    assert_eq!(e.poll_resize(0, id, false), None);
    let current = ram.put(abi::SurfaceTexture::default());
    e.call(&ram, call::SURFACE_GET_CURRENT_TEXTURE, &[surface, current]);
    let acquired: abi::SurfaceTexture = ram.get(current);
    rx.recv().unwrap()();
    assert_eq!(e.poll_resize(0, id, false), None);
    assert_eq!(e.surface.texture.as_ref().unwrap().width(), 8);
    e.release(acquired.texture as u64).unwrap();
    assert_eq!(e.poll_resize(1, id, false), Some(5));
    assert_eq!(e.poll_resize(0, id, false), Some(0));
    assert_eq!(e.surface.texture.as_ref().unwrap().width(), 16);
    assert_eq!(e.vram_held(), e.surface_held);
    let id = e.begin_resize(&ram, surface, config(24), &tx).unwrap();
    assert_eq!(e.poll_resize(0, id, true), Some(5));
    rx.recv().unwrap()();
    e.reap_cancelled();
    assert_eq!(e.surface.texture.as_ref().unwrap().width(), 16);
    assert_eq!(e.vram_held(), e.surface_held);
}

#[test]
fn a_synchronous_configure_waits_for_a_superseded_resize() {
    let ram = Ram::new();
    let Some((mut e, instance, device)) = engine(&ram) else {
        return;
    };
    let surface = e.call(&ram, call::INSTANCE_CREATE_SURFACE, &[instance, 0]);
    let config = |width| {
        ram.put(abi::SurfaceConfiguration {
            device: device as u32,
            format: abi::enums::texture_format::RGBA8_UNORM,
            width,
            height: 4,
            ..Default::default()
        })
    };
    e.call(&ram, call::SURFACE_CONFIGURE, &[surface, config(8)]);
    let (tx, rx) = std::sync::mpsc::channel::<Box<dyn FnOnce() + Send>>();
    let id = e.begin_resize(&ram, surface, config(16), &tx).unwrap();
    let worker = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(50));
        rx.recv().unwrap()()
    });
    e.call(&ram, call::SURFACE_CONFIGURE, &[surface, config(12)]);
    assert!(e.resize.is_none());
    assert_eq!(e.surface.texture.as_ref().unwrap().width(), 12);
    assert_eq!(e.vram_held(), e.surface_held);
    assert_eq!(e.poll_resize(0, id, false), Some(5));
    worker.join().unwrap();
}

#[test]
fn async_writes_check_sources_and_retain_destinations() {
    let ram = Ram::new();
    let Some((mut e, _, device)) = engine(&ram) else { return };
    let q = e.call(&ram, call::DEVICE_GET_QUEUE, &[device]);
    let b = buffer(&mut e, &ram, device, flags::buffer_usage::MAP_READ, &[0; 8]);
    assert!(e.upload_job(&ram, &[q, b, 1, 0, 0, 4]).is_err());
    assert!(e.upload_job(&ram, &[q, b, 8, 0, 0, 4]).is_err());
    let short = e.upload_job(&ram, &[q, b, 0, 0, 4, 4]).unwrap();
    assert!(short(&[0; 4]).is_err());
    let write = e.upload_job(&ram, &[q, b, 4, 0, 4, 4]).unwrap();
    let native = e.buffer(b).unwrap();
    e.release(b).unwrap();
    write(&[0, 0, 0, 0, 1, 2, 3, 4]).unwrap();
    e.queue.submit([]);
    native.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
    e.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    assert_eq!(
        &*native.slice(..).get_mapped_range().unwrap(),
        &[0, 0, 0, 0, 1, 2, 3, 4]
    );
}

#[test]
fn texture_write_snapshots_padded_rows_partial_mip_and_layers() {
    let ram = Ram::new();
    let Some((mut e, _, device)) = engine(&ram) else { return };
    let q = e.call(&ram, call::DEVICE_GET_QUEUE, &[device]);
    let texture = e.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: 8,
            height: 8,
            depth_or_array_layers: 2,
        },
        mip_level_count: 2,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        view_formats: &[],
        usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
        texture_binding_view_dimension: None,
    });
    let handle = e.insert(Object::Texture(texture.clone()));
    let to = ram.put(abi::TexelCopyTextureInfo {
        texture: handle as u32,
        mip_level: 1,
        origin: abi::Origin3D { x: 1, y: 1, z: 0 },
        ..abi::TexelCopyTextureInfo::INIT
    });
    let layout = ram.put(abi::TexelCopyBufferLayout {
        offset: 4,
        bytes_per_row: 12,
        rows_per_image: 3,
    });
    let size = ram.put(abi::Extent3D {
        width: 2,
        height: 2,
        depth_or_array_layers: 2,
    });
    let args = [q, to, layout, 0, size];
    let invalid = e.upload_job(&ram, &args).unwrap();
    assert!(invalid(&[0; 59]).is_err());
    let write = e.upload_job(&ram, &args).unwrap();
    assert!(ram.write(to, &[0; 24]));
    assert!(ram.write(layout, &[0; 16]));
    assert!(ram.write(size, &[0; 12]));
    e.release(handle).unwrap();
    let bytes = (0..60u8).collect::<Vec<_>>();
    write(&bytes).unwrap();
    let read = e.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 2048,
        mapped_at_creation: false,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
    });
    let mut cmd = e.device.create_command_encoder(&Default::default());
    cmd.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            mip_level: 1,
            ..texture.as_image_copy()
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &read,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(256),
                rows_per_image: Some(4),
            },
        },
        wgpu::Extent3d {
            width: 4,
            height: 4,
            depth_or_array_layers: 2,
        },
    );
    e.queue.submit([cmd.finish()]);
    read.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
    e.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let mapped = read.slice(..).get_mapped_range().unwrap();
    for (dst, src) in [(260, 4), (516, 16), (1284, 40), (1540, 52)] {
        assert_eq!(mapped[dst..dst + 8], bytes[src..src + 8]);
        assert_eq!(mapped[dst - 4..dst], [0; 4]);
    }
}
