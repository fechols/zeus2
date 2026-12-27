//! Compile owned pipeline recipes without holding the dispatch lock.
use super::*;
use std::sync::mpsc::{self, Receiver, SyncSender};

pub(super) struct Builder {
    device: wgpu::Device,
    shaders: HashMap<u64, Arc<shader::Shader>>,
    pipeline_cache: Option<wgpu::PipelineCache>,
}
impl Builder {
    /// The layout of a pipeline: its own, or the one its stages imply.
    fn layout_or_implied<'a>(
        &self,
        layout: &'a Option<recipe::Layout>,
        stages: &[(&shader::Shader, shader::Stage, Option<&str>)],
    ) -> R<std::borrow::Cow<'a, recipe::Layout>> {
        Ok(match layout {
            Some(l) => std::borrow::Cow::Borrowed(l),
            None => std::borrow::Cow::Owned(shader::implied(stages, self.device.limits().max_bind_groups)?),
        })
    }

    fn module(&self, hash: u64) -> R<&shader::Shader> {
        self.shaders
            .get(&hash)
            .map(Arc::as_ref)
            .ok_or("a pipeline of a shader module the cartridge does not have".into())
    }

    pub(super) fn make_compute_pipeline(&self, r: &recipe::Compute, label: Option<&str>) -> R<wgpu::ComputePipeline> {
        let module = self.module(r.module)?;
        let described = self.layout_or_implied(&r.layout, &[(module, shader::Stage::Compute, r.entry.as_deref())])?;
        let stage = module.stage(
            &self.device,
            &described,
            shader::Stage::Compute,
            r.entry.as_deref(),
            None,
        )?;
        let layout = self.pipeline_layout(&described)?;
        Ok(self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label,
            layout: Some(&layout),
            module: &stage.module,
            entry_point: Some(&stage.entry),
            compilation_options: Default::default(),
            cache: self.pipeline_cache.as_ref(),
        }))
    }

    pub(super) fn bind_group_layout(
        &self,
        bindings: &[recipe::Binding],
        label: Option<&str>,
    ) -> R<wgpu::BindGroupLayout> {
        let entries = bindings.iter().map(conv::layout_entry).collect::<R<Vec<_>>>()?;
        for e in &entries {
            if let wgpu::BindingType::StorageTexture { format, access, .. } = e.ty {
                conv::check_storage(format, access, self.device.features())?;
            }
        }
        Ok(self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label,
            entries: &entries,
        }))
    }

    /// The pipeline layout a description is of. Its groups' layouts are
    /// made again here: two layouts of the same bindings are one to the
    /// GPU, so a bind group made with the program's fits the pipeline.
    pub(super) fn pipeline_layout(&self, l: &recipe::Layout) -> R<wgpu::PipelineLayout> {
        let groups = l
            .groups
            .iter()
            .map(|g| g.as_ref().map(|b| self.bind_group_layout(b, None)).transpose())
            .collect::<R<Vec<_>>>()?;
        let groups: Vec<Option<&wgpu::BindGroupLayout>> = groups.iter().map(Option::as_ref).collect();
        Ok(self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &groups,
            immediate_size: l.immediate_size,
        }))
    }

    pub(super) fn check_attachment(&self, format: wgpu::TextureFormat, samples: u32) -> R<wgpu::TextureFormatFeatures> {
        conv::check_texture(
            format,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
            samples,
            self.device.features(),
        )
    }

    /// The pipeline a recipe describes, made now. Its modules are ones
    /// this engine has made.
    pub(super) fn make_render_pipeline(&self, r: &Recipe, label: Option<&str>) -> R<wgpu::RenderPipeline> {
        let locations: Vec<u32> = r
            .buffers
            .iter()
            .flat_map(|b| b.attributes.iter().map(|a| a.2))
            .collect();
        let (vertex_module, fragment_module) = (
            self.module(r.vertex)?,
            r.fragment.as_ref().map(|f| self.module(f.module)).transpose()?,
        );
        let mut stages = vec![(vertex_module, shader::Stage::Vertex, r.vertex_entry.as_deref())];
        if let (Some(module), Some(f)) = (fragment_module, &r.fragment) {
            stages.push((module, shader::Stage::Fragment, f.entry.as_deref()));
        }
        let described = self.layout_or_implied(&r.layout, &stages)?;
        let vertex = vertex_module.stage(
            &self.device,
            &described,
            shader::Stage::Vertex,
            r.vertex_entry.as_deref(),
            Some(&locations),
        )?;
        // Each buffer's attributes, then the layouts that borrow them.
        let mut attributes = Vec::new();
        for b in &r.buffers {
            let list = b
                .attributes
                .iter()
                .map(|&(format, offset, shader_location)| {
                    Ok(wgpu::VertexAttribute {
                        format: conv::vertex_format(format)?,
                        offset,
                        shader_location,
                    })
                })
                .collect::<R<Vec<_>>>()?;
            attributes.push(list);
        }
        let mut buffers = Vec::new();
        for (b, attributes) in r.buffers.iter().zip(&attributes) {
            // No step mode and no attributes: a slot left out.
            buffers.push(if b.step_mode == 0 && attributes.is_empty() {
                None
            } else {
                Some(wgpu::VertexBufferLayout {
                    array_stride: b.stride,
                    step_mode: conv::step_mode(b.step_mode)?,
                    attributes,
                })
            });
        }

        let face = |f: [u32; 4]| {
            conv::stencil_face(&abi::StencilFaceState {
                compare: f[0],
                fail_op: f[1],
                depth_fail_op: f[2],
                pass_op: f[3],
            })
        };
        let depth_stencil = match &r.depth_stencil {
            None => None,
            Some(s) => Some(wgpu::DepthStencilState {
                format: conv::format(s.format)?,
                depth_write_enabled: match s.depth_write {
                    enums::optional_bool::FALSE => Some(false),
                    enums::optional_bool::TRUE => Some(true),
                    _ => None,
                },
                depth_compare: conv::compare(s.depth_compare)?,
                stencil: wgpu::StencilState {
                    front: face(s.faces[0])?,
                    back: face(s.faces[1])?,
                    read_mask: s.read_mask,
                    write_mask: s.write_mask,
                },
                bias: wgpu::DepthBiasState {
                    constant: s.bias,
                    slope_scale: s.slope_scale,
                    clamp: s.clamp,
                },
            }),
        };

        let [samples, mask, alpha_to_coverage] = r.multisample;
        if let Some(ds) = &depth_stencil {
            self.check_attachment(ds.format, samples)?;
        }
        let fragment = match (fragment_module, &r.fragment) {
            (Some(module), Some(f)) => Some(module.stage(
                &self.device,
                &described,
                shader::Stage::Fragment,
                f.entry.as_deref(),
                None,
            )?),
            _ => None,
        };
        let mut targets = Vec::new();
        for t in r.fragment.iter().flat_map(|f| &f.targets) {
            let part = |c: [u32; 3]| {
                conv::blend_component(&abi::BlendComponent {
                    operation: c[0],
                    src_factor: c[1],
                    dst_factor: c[2],
                })
            };
            targets.push(match conv::format_or_none(t.format)? {
                None => None,
                Some(format) => {
                    let caps = self.check_attachment(format, samples)?;
                    if t.blend.is_some() && !caps.flags.contains(wgpu::TextureFormatFeatureFlags::BLENDABLE) {
                        return Err(format!("{format:?} is not blendable on the console"));
                    }
                    let blend = match t.blend {
                        None => None,
                        Some(b) => Some(wgpu::BlendState {
                            color: part(b[0])?,
                            alpha: part(b[1])?,
                        }),
                    };
                    Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: conv::color_writes(t.write_mask)?,
                    })
                }
            });
        }

        let [topology, strip, front_face, cull_mode, unclipped_depth] = r.primitive;
        let layout = self.pipeline_layout(&described)?;
        Ok(self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label,
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &vertex.module,
                entry_point: Some(&vertex.entry),
                compilation_options: Default::default(),
                buffers: &buffers,
            },
            primitive: wgpu::PrimitiveState {
                topology: conv::topology(topology)?,
                strip_index_format: if strip == 0 {
                    None
                } else {
                    Some(conv::index_format(strip)?)
                },
                front_face: conv::front_face(front_face)?,
                cull_mode: conv::cull_mode(cull_mode)?,
                unclipped_depth: unclipped_depth != 0,
                ..Default::default()
            },
            depth_stencil,
            multisample: wgpu::MultisampleState {
                count: samples,
                mask: mask as u64,
                alpha_to_coverage_enabled: alpha_to_coverage != 0,
            },
            fragment: fragment.as_ref().map(|stage| wgpu::FragmentState {
                module: &stage.module,
                entry_point: Some(&stage.entry),
                compilation_options: Default::default(),
                targets: &targets,
            }),
            multiview_mask: None,
            cache: self.pipeline_cache.as_ref(),
        }))
    }
}

enum Made {
    Render(wgpu::RenderPipeline),
    Compute(wgpu::ComputePipeline),
}
type Build = (Builder, Vec<u8>, Option<String>);
pub(super) struct Compiler {
    tx: SyncSender<Build>,
    rx: Receiver<(Vec<u8>, R<Made>)>,
    pending: HashMap<u64, Vec<u64>>,
}
impl Compiler {
    pub(super) fn new() -> R<Self> {
        let (tx, work) = mpsc::sync_channel::<Build>(256);
        let (done, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("pipelines".into())
            .spawn(move || {
                while let Ok((builder, bytes, label)) = work.recv() {
                    let result = catch_unwind(AssertUnwindSafe(|| {
                        shader::validated(&builder.device, || {
                            if recipe::is_compute(&bytes) {
                                builder
                                    .make_compute_pipeline(&recipe::Compute::from_bytes(&bytes)?, label.as_deref())
                                    .map(Made::Compute)
                            } else {
                                builder
                                    .make_render_pipeline(&Recipe::from_bytes(&bytes)?, label.as_deref())
                                    .map(Made::Render)
                            }
                        })
                    }))
                    .unwrap_or_else(|_| Err("GPU compilation failed".into()));
                    if done.send((bytes, result)).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            tx,
            rx,
            pending: HashMap::new(),
        })
    }
}

impl Engine {
    pub(super) fn builder(&self) -> Builder {
        Builder {
            device: self.device.clone(),
            pipeline_cache: self.pipeline_cache.clone(),
            shaders: self.shaders.clone(),
        }
    }
    fn pipeline_event(&mut self, future: u64, hash: u64, error: Option<&str>) {
        let value = if error.is_some() {
            0
        } else if let Some(p) = self.pipelines.get(&hash) {
            self.insert(Object::RenderPipeline(p.clone()))
        } else if let Some(p) = self.compute_pipelines.get(&hash) {
            self.insert(Object::ComputePipeline(p.clone()))
        } else {
            0
        };
        self.events.lock().unwrap().push_back(Event {
            future,
            kind: 4,
            status: if value == 0 { 3 } else { 1 },
            device: value,
            error: 0,
            message: error.unwrap_or_default().into(),
        });
    }
    pub(super) fn queue_pipeline(&mut self, owner: usize, request: R<(Vec<u8>, Option<String>)>) -> R<u64> {
        let future = self.future(owner);
        let (bytes, label) = match request {
            Ok(r) => r,
            Err(e) => {
                self.pipeline_event(future, 0, Some(&e));
                return Ok(future);
            }
        };
        let hash = source_hash(&bytes);
        if self.pipelines.contains_key(&hash) || self.compute_pipelines.contains_key(&hash) {
            self.pipeline_event(future, hash, None);
        } else if self.compiler.pending.values().map(Vec::len).sum::<usize>() >= 256 {
            self.pipeline_event(future, hash, Some("too many pending pipelines"));
        } else if let Some(waiters) = self.compiler.pending.get_mut(&hash) {
            waiters.push(future);
        } else if self.compiler.tx.try_send((self.builder(), bytes, label)).is_ok() {
            self.compiler.pending.insert(hash, vec![future]);
        } else {
            self.pipeline_event(future, hash, Some("pipeline queue unavailable"))
        }
        Ok(future)
    }
    pub(super) fn collect_pipelines(&mut self) {
        while let Ok((bytes, result)) = self.compiler.rx.try_recv() {
            let hash = source_hash(&bytes);
            let error = match result {
                Ok(made) => {
                    match made {
                        Made::Render(p) => {
                            self.pipelines.insert(hash, p);
                        }
                        Made::Compute(p) => {
                            self.compute_pipelines.insert(hash, p);
                        }
                    }
                    self.seen.push(bytes);
                    self.undeclared += 1;
                    None
                }
                Err(e) => Some(e),
            };
            for future in self.compiler.pending.remove(&hash).unwrap_or_default() {
                self.pipeline_event(future, hash, error.as_deref());
            }
        }
    }
}
