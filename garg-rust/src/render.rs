//! wgpu renderer: draws chunk meshes into an offscreen color+depth target, then copies the
//! result into the egui window with a fullscreen triangle.

use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui_wgpu::{self, wgpu};
use eframe::wgpu::util::DeviceExt;
use glam::{Mat4, Vec3, Vec4};
use parking_lot::Mutex;

use crate::assets::ATLAS_SIZE;
use crate::mesh::Vertex;
use crate::world_view::MeshUpdate;

const OFFSCREEN_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SLOT: u64 = 256; // dynamic uniform alignment

const SHADER: &str = r#"
struct Globals { view_proj: mat4x4<f32>, fog_color: vec4<f32>, fog: vec4<f32> };
struct Chunk { offset: vec4<f32> };
@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
@group(1) @binding(0) var<uniform> c: Chunk;

struct VIn { @location(0) pos: vec3<f32>, @location(1) uv: vec2<f32>, @location(2) color: vec4<f32> };
struct VOut { @builtin(position) clip: vec4<f32>, @location(0) uv: vec2<f32>, @location(1) color: vec4<f32>, @location(2) dist: f32 };

@vertex fn vs(v: VIn) -> VOut {
    var o: VOut;
    let world = v.pos + c.offset.xyz;
    o.clip = g.view_proj * vec4<f32>(world, 1.0);
    o.uv = v.uv;
    o.color = v.color;
    o.dist = length(world.xz);
    return o;
}

fn fogged(rgb: vec3<f32>, dist: f32) -> vec3<f32> {
    let f = smoothstep(g.fog.x, g.fog.y, dist);
    return mix(rgb, g.fog_color.rgb, f);
}

@fragment fn fs_opaque(i: VOut) -> @location(0) vec4<f32> {
    let t = textureSample(atlas, samp, i.uv);
    if (t.a < 0.5) { discard; }
    return vec4<f32>(fogged(t.rgb * i.color.rgb, i.dist), 1.0);
}

@fragment fn fs_trans(i: VOut) -> @location(0) vec4<f32> {
    let t = textureSample(atlas, samp, i.uv);
    let a = t.a * i.color.a;
    if (a < 0.02) { discard; }
    return vec4<f32>(fogged(t.rgb * i.color.rgb, i.dist), a);
}
"#;

const BLIT: &str = r#"
@group(0) @binding(0) var img: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
struct VOut { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn vs(@builtin(vertex_index) i: u32) -> VOut {
    var o: VOut;
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    o.pos = vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2<f32>(p.x, 1.0 - p.y);
    return o;
}
@fragment fn fs(i: VOut) -> @location(0) vec4<f32> { return textureSample(img, samp, i.uv); }
"#;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    fog_color: [f32; 4],
    fog: [f32; 4],
}

struct GpuMesh {
    origin: [i32; 3],
    opaque: Option<(wgpu::Buffer, wgpu::Buffer, u32)>,
    trans: Option<(wgpu::Buffer, wgpu::Buffer, u32)>,
}

struct Target {
    size: [u32; 2],
    color_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    blit_bind: wgpu::BindGroup,
}

pub struct Resources {
    opaque_pipe: wgpu::RenderPipeline,
    trans_pipe: wgpu::RenderPipeline,
    blit_pipe: wgpu::RenderPipeline,
    globals: wgpu::Buffer,
    atlas: wgpu::Texture,
    bind0: wgpu::BindGroup,
    chunk_layout: wgpu::BindGroupLayout,
    chunk_buf: wgpu::Buffer,
    chunk_bind: wgpu::BindGroup,
    chunk_capacity: u64,
    blit_layout: wgpu::BindGroupLayout,
    sampler_linear: wgpu::Sampler,
    meshes: HashMap<(i32, i32), GpuMesh>,
    target: Option<Target>,
}

impl Resources {
    pub fn new(device: &wgpu::Device, target_format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("world"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let blit = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("blit"),
            source: wgpu::ShaderSource::Wgsl(BLIT.into()),
        });
        let layout0 = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let chunk_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("chunk"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: wgpu::BufferSize::new(16),
                },
                count: None,
            }],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("world"),
            bind_group_layouts: &[Some(&layout0), Some(&chunk_layout)],
            immediate_size: 0,
        });
        let vlayout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Unorm8x4],
        };
        let make = |fs: &str, blend: Option<wgpu::BlendState>, depth_write: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fs),
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
                    buffers: &[Some(vlayout.clone())],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    targets: &[Some(wgpu::ColorTargetState { format: OFFSCREEN_FORMAT, blend, write_mask: wgpu::ColorWrites::ALL })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(depth_write),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let opaque_pipe = make("fs_opaque", None, true);
        let trans_pipe = make("fs_trans", Some(wgpu::BlendState::ALPHA_BLENDING), false);

        let blit_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("blit"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let blit_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("blit"),
            bind_group_layouts: &[Some(&blit_layout)],
            immediate_size: 0,
        });
        let blit_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("blit"),
            layout: Some(&blit_pl),
            vertex: wgpu::VertexState { module: &blit, entry_point: Some("vs"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &blit,
                entry_point: Some("fs"),
                targets: &[Some(wgpu::ColorTargetState { format: target_format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });

        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let atlas = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("atlas"),
            size: wgpu::Extent3d { width: ATLAS_SIZE, height: ATLAS_SIZE, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let nearest = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("nearest"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let sampler_linear = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("linear"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let bind0 = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout: &layout0,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&atlas.create_view(&Default::default())),
                },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&nearest) },
            ],
        });
        let (chunk_buf, chunk_bind) = Self::chunk_buffer(device, &chunk_layout, 512);
        Resources {
            opaque_pipe,
            trans_pipe,
            blit_pipe,
            globals,
            atlas,
            bind0,
            chunk_layout,
            chunk_buf,
            chunk_bind,
            chunk_capacity: 512,
            blit_layout,
            sampler_linear,
            meshes: HashMap::new(),
            target: None,
        }
    }

    fn chunk_buffer(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, n: u64) -> (wgpu::Buffer, wgpu::BindGroup) {
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("chunk offsets"),
            size: n * SLOT,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("chunk"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &buf, offset: 0, size: wgpu::BufferSize::new(16) }),
            }],
        });
        (buf, bind)
    }

    fn ensure_target(&mut self, device: &wgpu::Device, size: [u32; 2]) {
        if self.target.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let ext = wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 };
        let color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen"),
            size: ext,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: OFFSCREEN_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
            size: ext,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let color_view = color.create_view(&Default::default());
        let blit_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("blit"),
            layout: &self.blit_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&color_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler_linear) },
            ],
        });
        self.target = Some(Target { size, color_view, depth_view: depth.create_view(&Default::default()), blit_bind });
    }
}

/// Shared between the window and the renderer: meshes and atlas waiting to be uploaded.
pub struct Feed {
    pub meshes: Arc<Mutex<Vec<MeshUpdate>>>,
    pub atlas: Arc<Mutex<Option<Vec<u8>>>>,
}

pub struct Camera {
    pub eye: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub fov: f32,
    pub sky: [f32; 3],
}

pub struct WorldCallback {
    pub feed: Arc<Feed>,
    pub camera: Camera,
    pub size_px: [u32; 2],
}

/// Right-handed view matrix for a camera at the origin looking along `dir`.
fn look_to(dir: Vec3) -> Mat4 {
    let f = dir.normalize();
    let s = f.cross(Vec3::Y).normalize();
    let u = s.cross(f);
    Mat4::from_cols(
        Vec4::new(s.x, u.x, -f.x, 0.0),
        Vec4::new(s.y, u.y, -f.y, 0.0),
        Vec4::new(s.z, u.z, -f.z, 0.0),
        Vec4::new(0.0, 0.0, 0.0, 1.0),
    )
}

/// Right-handed perspective projection with depth 0..1 (wgpu convention).
fn perspective(fov_y: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1.0 / (fov_y / 2.0).tan();
    Mat4::from_cols(
        Vec4::new(f / aspect, 0.0, 0.0, 0.0),
        Vec4::new(0.0, f, 0.0, 0.0),
        Vec4::new(0.0, 0.0, far / (near - far), -1.0),
        Vec4::new(0.0, 0.0, near * far / (near - far), 0.0),
    )
}

fn upload(device: &wgpu::Device, v: &[Vertex], i: &[u32]) -> Option<(wgpu::Buffer, wgpu::Buffer, u32)> {
    if i.is_empty() {
        return None;
    }
    let vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("verts"),
        contents: bytemuck::cast_slice(v),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("idx"),
        contents: bytemuck::cast_slice(i),
        usage: wgpu::BufferUsages::INDEX,
    });
    Some((vb, ib, i.len() as u32))
}

impl egui_wgpu::CallbackTrait for WorldCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &egui_wgpu::ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(res) = resources.get_mut::<Resources>() else { return vec![] };
        let size = [self.size_px[0].max(1), self.size_px[1].max(1)];
        res.ensure_target(device, size);

        if let Some(px) = self.feed.atlas.lock().take() {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &res.atlas, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                &px,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(ATLAS_SIZE * 4), rows_per_image: Some(ATLAS_SIZE) },
                wgpu::Extent3d { width: ATLAS_SIZE, height: ATLAS_SIZE, depth_or_array_layers: 1 },
            );
        }
        for (key, upd) in self.feed.meshes.lock().drain(..) {
            match upd {
                None => {
                    res.meshes.remove(&key);
                }
                Some((min_y, data)) => {
                    res.meshes.insert(
                        key,
                        GpuMesh {
                            origin: [key.0 * 16, min_y, key.1 * 16],
                            opaque: upload(device, &data.opaque, &data.opaque_idx),
                            trans: upload(device, &data.trans, &data.trans_idx),
                        },
                    );
                }
            }
        }
        if res.meshes.len() as u64 > res.chunk_capacity {
            let n = (res.meshes.len() as u64).next_power_of_two();
            let (b, g) = Resources::chunk_buffer(device, &res.chunk_layout, n);
            res.chunk_buf = b;
            res.chunk_bind = g;
            res.chunk_capacity = n;
        }

        // Camera-relative rendering keeps float precision good far from 0,0.
        let cam = &self.camera;
        let (yaw, pitch) = (cam.yaw.to_radians(), cam.pitch.to_radians());
        let fwd = Vec3::new(-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos());
        let view = look_to(fwd);
        let aspect = size[0] as f32 / size[1] as f32;
        let proj = perspective(cam.fov.to_radians(), aspect, 0.05, 600.0);
        let far = (crate::world_view::RENDER_DISTANCE as f32) * 16.0;
        let g = Globals {
            view_proj: (proj * view).to_cols_array_2d(),
            fog_color: [cam.sky[0], cam.sky[1], cam.sky[2], 1.0],
            fog: [far * 0.6, far * 0.95, 0.0, 0.0],
        };
        queue.write_buffer(&res.globals, 0, bytemuck::bytes_of(&g));

        // Per-chunk offsets, nearest chunks first (helps translucency a bit).
        let mut order: Vec<((i32, i32), [f32; 3])> = res
            .meshes
            .iter()
            .map(|(k, m)| {
                (*k, [
                    (m.origin[0] as f64 - cam.eye[0]) as f32,
                    (m.origin[1] as f64 - cam.eye[1]) as f32,
                    (m.origin[2] as f64 - cam.eye[2]) as f32,
                ])
            })
            .collect();
        order.sort_by(|a, b| {
            let d = |o: [f32; 3]| (o[0] + 8.0).powi(2) + (o[2] + 8.0).powi(2);
            d(a.1).total_cmp(&d(b.1))
        });
        let mut bytes = vec![0u8; (order.len() as u64 * SLOT) as usize];
        for (i, (_, o)) in order.iter().enumerate() {
            let at = i * SLOT as usize;
            bytes[at..at + 16].copy_from_slice(bytemuck::cast_slice(&[o[0], o[1], o[2], 0.0f32]));
        }
        if !bytes.is_empty() {
            queue.write_buffer(&res.chunk_buf, 0, &bytes);
        }

        let t = res.target.as_ref().unwrap();
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("world"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.color_view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: cam.sky[0] as f64,
                            g: cam.sky[1] as f64,
                            b: cam.sky[2] as f64,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.depth_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &res.bind0, &[]);
            pass.set_pipeline(&res.opaque_pipe);
            for (i, (k, _)) in order.iter().enumerate() {
                if let Some((vb, ib, n)) = &res.meshes[k].opaque {
                    pass.set_bind_group(1, &res.chunk_bind, &[(i as u64 * SLOT) as u32]);
                    pass.set_vertex_buffer(0, vb.slice(..));
                    pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..*n, 0, 0..1);
                }
            }
            pass.set_pipeline(&res.trans_pipe);
            for (i, (k, _)) in order.iter().enumerate().rev() {
                if let Some((vb, ib, n)) = &res.meshes[k].trans {
                    pass.set_bind_group(1, &res.chunk_bind, &[(i as u64 * SLOT) as u32]);
                    pass.set_vertex_buffer(0, vb.slice(..));
                    pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..*n, 0, 0..1);
                }
            }
        }
        vec![]
    }

    fn paint(&self, _info: eframe::egui::PaintCallbackInfo, pass: &mut wgpu::RenderPass<'static>, resources: &egui_wgpu::CallbackResources) {
        let Some(res) = resources.get::<Resources>() else { return };
        let Some(t) = &res.target else { return };
        pass.set_pipeline(&res.blit_pipe);
        pass.set_bind_group(0, &t.blit_bind, &[]);
        pass.draw(0..3, 0..1);
    }
}
