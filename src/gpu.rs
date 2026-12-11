//! Hardware-accelerated wgpu 30 PBR renderer:
//! 4x MSAA offscreen viewport, 2048x2048 PCF shadow map, cached high-poly GPU meshes,
//! dynamic object uniform buffer, egui_wgpu CallbackTrait integration, and headless GPU capture.
use crate::math::{Color, Mat4, Vec3};
use crate::mesh_gen::{build_high_poly_mesh, GpuVertex, MeshData};
use crate::modeling::EditableMesh;
use crate::render::{EditorCamera, RenderView};
use crate::scene::{DimensionMode, LightKind, MaterialPattern, MeshShape, NodeKind, Project, SceneNode};
use eframe::egui_wgpu::{self, CallbackResources, ScreenDescriptor};
use eframe::wgpu;
use eframe::wgpu::util::DeviceExt;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::num::NonZeroU64;

const SHADOW_SIZE: u32 = 2048;
const MSAA_SAMPLES: u32 = 4;
const OBJ_STRIDE: usize = 256; // Aligned to min_uniform_buffer_offset_alignment (256)

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PointLightGpu {
    pos_range: [f32; 4],
    col_intensity: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FrameUniforms {
    view_proj: [[f32; 4]; 4],
    inv_view_proj: [[f32; 4]; 4],
    light_view_proj: [[f32; 4]; 4],
    cam_pos_time: [f32; 4],
    sun_dir_intensity: [f32; 4],
    sun_color_flags: [f32; 4],
    sky_top_amb: [f32; 4],
    sky_bottom_fog: [f32; 4],
    fog_color_floor: [f32; 4],
    ambient_color_cnt: [f32; 4],
    point_lights: [PointLightGpu; 6],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ObjectUniforms {
    model: [[f32; 4]; 4],
    color: [f32; 4],
    secondary_color: [f32; 4],
    pbr: [f32; 4],
    extra: [f32; 4],
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum MeshKey {
    Builtin(u8),
    Terrain(u64, i32, i32, i32),
    CustomObj(u64),
    LiveModel,
}

fn mesh_key_for(node: &SceneNode) -> MeshKey {
    match node.mesh {
        MeshShape::Terrain => MeshKey::Terrain(
            node.terrain_seed,
            (node.terrain_height * 100.0) as i32,
            (node.scale.x * 10.0) as i32,
            (node.scale.z * 10.0) as i32,
        ),
        MeshShape::CustomObj => {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            node.obj_data.hash(&mut h);
            MeshKey::CustomObj(h.finish())
        }
        other => MeshKey::Builtin(other as u8),
    }
}

struct GpuMesh {
    vb: wgpu::Buffer,
    ib: wgpu::Buffer,
    index_count: u32,
}

struct ViewportTargets {
    width: u32,
    height: u32,
    msaa_view: wgpu::TextureView,
    resolve_tex: wgpu::Texture,
    resolve_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    blit_bg: wgpu::BindGroup,
}

#[derive(Clone)]
pub struct DrawCallData {
    key: MeshKey,
    uniform: ObjectUniforms,
    cast_shadow: bool,
    node_snapshot: Option<SceneNode>,
    live_mesh_rev: Option<(u64, std::sync::Arc<MeshData>)>,
}

#[derive(Clone)]
pub struct GpuFramePacket {
    pub width: u32,
    pub height: u32,
    frame_uniform: FrameUniforms,
    pub draw_calls: Vec<DrawCallData>,
    pub show_grid: bool,
    pub render_3d: bool,
    pub triangles_estimate: usize,
}

pub struct GpuSceneRenderer {
    shadow_pipeline: wgpu::RenderPipeline,
    sky_pipeline: wgpu::RenderPipeline,
    pbr_pipeline: wgpu::RenderPipeline,
    grid_pipeline: wgpu::RenderPipeline,
    blit_pipeline: wgpu::RenderPipeline,
    frame_buf: wgpu::Buffer,
    frame_bg: wgpu::BindGroup,
    shadow_frame_bg: wgpu::BindGroup,
    obj_bgl: wgpu::BindGroupLayout,
    obj_buf: wgpu::Buffer,
    obj_bg: wgpu::BindGroup,
    obj_capacity: usize,
    shadow_view: wgpu::TextureView,
    blit_bgl: wgpu::BindGroupLayout,
    blit_sampler: wgpu::Sampler,
    targets: Option<ViewportTargets>,
    meshes: HashMap<MeshKey, GpuMesh>,
    live_mesh_rev: u64,
    pub last_triangles: usize,
}

impl GpuSceneRenderer {
    pub fn new(device: &wgpu::Device, egui_target_format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("winter_wgsl"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!("shaders/winter.wgsl"))),
        });

        // Shadow depth texture (2048x2048 Depth32Float)
        let shadow_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("winter_shadow_map"),
            size: wgpu::Extent3d { width: SHADOW_SIZE, height: SHADOW_SIZE, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_view = shadow_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("winter_shadow_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });

        let frame_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("winter_frame_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(std::mem::size_of::<FrameUniforms>() as u64),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });

        let frame_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("winter_frame_uniform"),
            size: std::mem::size_of::<FrameUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let frame_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("winter_frame_bg"),
            layout: &frame_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: frame_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&shadow_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&shadow_sampler) },
            ],
        });

        let shadow_frame_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("winter_shadow_frame_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: NonZeroU64::new(std::mem::size_of::<FrameUniforms>() as u64),
                },
                count: None,
            }],
        });

        let shadow_frame_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("winter_shadow_frame_bg"),
            layout: &shadow_frame_bgl,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: frame_buf.as_entire_binding() }],
        });

        let obj_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("winter_obj_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: NonZeroU64::new(std::mem::size_of::<ObjectUniforms>() as u64),
                },
                count: None,
            }],
        });

        let obj_capacity = 256usize;
        let (obj_buf, obj_bg) = create_obj_buffer(device, &obj_bgl, obj_capacity);

        let shadow_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("winter_shadow_layout"),
            bind_group_layouts: &[Some(&shadow_frame_bgl), Some(&obj_bgl)],
            immediate_size: 0,
        });
        let scene_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("winter_scene_layout"),
            bind_group_layouts: &[Some(&frame_bgl), Some(&obj_bgl)],
            immediate_size: 0,
        });
        let frame_only_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("winter_frame_only_layout"),
            bind_group_layouts: &[Some(&frame_bgl)],
            immediate_size: 0,
        });

        let vbuf_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<GpuVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2],
        };

        let offscreen_format = wgpu::TextureFormat::Rgba8Unorm;

        // 1. Shadow Pipeline
        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("winter_shadow_pipe"),
            layout: Some(&shadow_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_shadow"),
                buffers: &[Some(vbuf_layout.clone())],
                compilation_options: Default::default(),
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: wgpu::DepthBiasState { constant: 2, slope_scale: 2.0, clamp: 0.0 },
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: None,
            multiview_mask: None,
            cache: None,
        });

        // 2. Sky Pipeline
        let sky_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("winter_sky_pipe"),
            layout: Some(&frame_only_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_sky"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: MSAA_SAMPLES, mask: !0, alpha_to_coverage_enabled: false },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_sky"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: offscreen_format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });

        // 3. High-Poly PBR Mesh Pipeline
        let pbr_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("winter_pbr_pipe"),
            layout: Some(&scene_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_pbr"),
                buffers: &[Some(vbuf_layout)],
                compilation_options: Default::default(),
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None, // Safe for Plane, Terrain, OBJ, and single-sided shapes
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: MSAA_SAMPLES, mask: !0, alpha_to_coverage_enabled: false },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_pbr"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: offscreen_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });

        // 4. Analytical Infinite Ground Grid Pipeline
        let grid_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("winter_grid_pipe"),
            layout: Some(&frame_only_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_grid"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: MSAA_SAMPLES, mask: !0, alpha_to_coverage_enabled: false },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_grid"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: offscreen_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });

        // 5. Blit Pipeline into egui
        let blit_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("winter_blit_bgl"),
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
        let blit_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("winter_blit_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let blit_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("winter_blit_layout"),
            bind_group_layouts: &[Some(&blit_bgl)],
            immediate_size: 0,
        });
        let blit_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("winter_blit_pipe"),
            layout: Some(&blit_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_blit"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_blit"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: egui_target_format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });

        // Pre-upload all standard high-poly meshes once on startup!
        let mut meshes = HashMap::new();
        for shape in [
            MeshShape::Box,
            MeshShape::Sphere,
            MeshShape::Plane,
            MeshShape::Cylinder,
            MeshShape::Capsule,
            MeshShape::Cone,
            MeshShape::Torus,
            MeshShape::Wedge,
            MeshShape::Arch,
            MeshShape::Stairs,
            MeshShape::Tree,
            MeshShape::Rock,
        ] {
            let mut dummy = SceneNode::default();
            dummy.mesh = shape;
            let data = build_high_poly_mesh(&dummy);
            meshes.insert(MeshKey::Builtin(shape as u8), upload_mesh(device, &data));
        }

        Self {
            shadow_pipeline,
            sky_pipeline,
            pbr_pipeline,
            grid_pipeline,
            blit_pipeline,
            frame_buf,
            frame_bg,
            shadow_frame_bg,
            obj_bgl,
            obj_buf,
            obj_bg,
            obj_capacity,
            shadow_view,
            blit_bgl,
            blit_sampler,
            targets: None,
            meshes,
            live_mesh_rev: 0,
            last_triangles: 0,
        }
    }

    fn ensure_targets(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        let w = width.clamp(64, 3840);
        let h = height.clamp(64, 2160);
        if let Some(ref t) = self.targets {
            if t.width == w && t.height == h {
                return;
            }
        }
        let offscreen_format = wgpu::TextureFormat::Rgba8Unorm;
        let msaa_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("winter_msaa_color"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: MSAA_SAMPLES,
            dimension: wgpu::TextureDimension::D2,
            format: offscreen_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let resolve_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("winter_resolve_color"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: offscreen_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("winter_msaa_depth"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: MSAA_SAMPLES,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let msaa_view = msaa_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let resolve_view = resolve_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let blit_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("winter_blit_bg"),
            layout: &self.blit_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&resolve_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.blit_sampler) },
            ],
        });
        self.targets = Some(ViewportTargets {
            width: w,
            height: h,
            msaa_view,
            resolve_tex,
            resolve_view,
            depth_view,
            blit_bg,
        });
    }

    pub fn render_packet(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, pkt: &GpuFramePacket) {
        self.ensure_targets(device, pkt.width, pkt.height);

        // Ensure dynamic meshes (Terrain/OBJ/LiveModel) are uploaded & cached
        for dc in &pkt.draw_calls {
            if let Some((rev, ref data)) = dc.live_mesh_rev {
                if rev != self.live_mesh_rev || !self.meshes.contains_key(&MeshKey::LiveModel) {
                    self.meshes.insert(MeshKey::LiveModel, upload_mesh(device, data));
                    self.live_mesh_rev = rev;
                }
            } else if !self.meshes.contains_key(&dc.key) {
                if let Some(ref node) = dc.node_snapshot {
                    let data = build_high_poly_mesh(node);
                    self.meshes.insert(dc.key.clone(), upload_mesh(device, &data));
                }
            }
        }

        // Grow dynamic object uniform buffer if needed
        let count = pkt.draw_calls.len().max(1);
        if count > self.obj_capacity {
            self.obj_capacity = count.next_power_of_two();
            let (buf, bg) = create_obj_buffer(device, &self.obj_bgl, self.obj_capacity);
            self.obj_buf = buf;
            self.obj_bg = bg;
        }

        // Pack all ObjectUniforms into a single 256-byte-aligned staging slice & upload once!
        let mut raw = vec![0u8; count * OBJ_STRIDE];
        for (i, dc) in pkt.draw_calls.iter().enumerate() {
            let bytes = bytemuck::bytes_of(&dc.uniform);
            raw[i * OBJ_STRIDE..i * OBJ_STRIDE + bytes.len()].copy_from_slice(bytes);
        }
        queue.write_buffer(&self.frame_buf, 0, bytemuck::bytes_of(&pkt.frame_uniform));
        if !pkt.draw_calls.is_empty() {
            queue.write_buffer(&self.obj_buf, 0, &raw);
        }

        // Pass 1: 2048x2048 Hardware Shadow Map
        if pkt.render_3d {
            let mut sp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("winter_shadow_pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            sp.set_pipeline(&self.shadow_pipeline);
            sp.set_bind_group(0, &self.shadow_frame_bg, &[]);
            for (i, dc) in pkt.draw_calls.iter().enumerate() {
                if !dc.cast_shadow {
                    continue;
                }
                if let Some(mesh) = self.meshes.get(&dc.key) {
                    sp.set_bind_group(1, &self.obj_bg, &[(i * OBJ_STRIDE) as u32]);
                    sp.set_vertex_buffer(0, mesh.vb.slice(..));
                    sp.set_index_buffer(mesh.ib.slice(..), wgpu::IndexFormat::Uint32);
                    sp.draw_indexed(0..mesh.index_count, 0, 0..1);
                }
            }
        }

        // Pass 2: 4x MSAA Sky + PBR Meshes + Infinite Grid
        let targets = self.targets.as_ref().unwrap();
        let mut tris = 0usize;
        {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("winter_main_3d_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.msaa_view,
                    depth_slice: None,
                    resolve_target: Some(&targets.resolve_view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.03, g: 0.05, b: 0.10, a: 1.0 }),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &targets.depth_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            // Procedural Sky
            rp.set_pipeline(&self.sky_pipeline);
            rp.set_bind_group(0, &self.frame_bg, &[]);
            rp.draw(0..3, 0..1);

            if pkt.render_3d {
                // High-Poly PBR Meshes
                rp.set_pipeline(&self.pbr_pipeline);
                rp.set_bind_group(0, &self.frame_bg, &[]);
                for (i, dc) in pkt.draw_calls.iter().enumerate() {
                    if let Some(mesh) = self.meshes.get(&dc.key) {
                        rp.set_bind_group(1, &self.obj_bg, &[(i * OBJ_STRIDE) as u32]);
                        rp.set_vertex_buffer(0, mesh.vb.slice(..));
                        rp.set_index_buffer(mesh.ib.slice(..), wgpu::IndexFormat::Uint32);
                        rp.draw_indexed(0..mesh.index_count, 0, 0..1);
                        tris += (mesh.index_count / 3) as usize;
                    }
                }

                // Infinite Analytical Ground Grid
                if pkt.show_grid {
                    rp.set_pipeline(&self.grid_pipeline);
                    rp.set_bind_group(0, &self.frame_bg, &[]);
                    rp.draw(0..6, 0..1);
                }
            }
        }
        self.last_triangles = tris;
    }

    pub fn paint_blit(&self, render_pass: &mut wgpu::RenderPass<'static>) {
        if let Some(ref t) = self.targets {
            render_pass.set_pipeline(&self.blit_pipeline);
            render_pass.set_bind_group(0, &t.blit_bg, &[]);
            render_pass.draw(0..3, 0..1);
        }
    }
}

pub struct WinterGpuCallback {
    pub packet: GpuFramePacket,
}

impl egui_wgpu::CallbackTrait for WinterGpuCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen_descriptor: &ScreenDescriptor,
        egui_encoder: &mut wgpu::CommandEncoder,
        callback_resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(renderer) = callback_resources.get_mut::<GpuSceneRenderer>() {
            renderer.render_packet(device, queue, egui_encoder, &self.packet);
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: eframe::egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        callback_resources: &CallbackResources,
    ) {
        if let Some(renderer) = callback_resources.get::<GpuSceneRenderer>() {
            renderer.paint_blit(render_pass);
        }
    }
}

/// Build the per-frame GPU packet from the current `Project` and camera.
pub fn build_frame_packet(
    proj: &Project,
    width: u32,
    height: u32,
    view_mode: RenderView,
    editor_cam: EditorCamera,
    selected_id: Option<&str>,
    show_grid: bool,
    time: f32,
) -> (GpuFramePacket, Mat4, Vec3, f32) {
    let aspect = (width.max(1) as f32) / (height.max(1) as f32);
    let (eye, view, fov_rad) = resolve_camera(proj, view_mode, editor_cam);
    let proj_mat = perspective_wgpu(fov_rad, aspect, 0.15, 220.0);
    let vp = proj_mat.mul(&view);
    let inv_vp = mat4_inverse(&vp).unwrap_or_else(Mat4::identity);

    // Primary directional sun + up to 6 point lights
    let mut sun_dir = Vec3::new(0.45, 0.82, 0.35).normalized();
    let mut sun_col = Color::WHITE;
    let mut sun_int = 1.35_f32;
    let mut has_sun = false;
    let mut point_lights = [PointLightGpu { pos_range: [0.0; 4], col_intensity: [0.0; 4] }; 6];
    let mut pl_count = 0usize;

    for n in &proj.nodes {
        if !proj.is_effectively_visible(&n.id) || n.kind != NodeKind::Light3D {
            continue;
        }
        match n.light_kind {
            LightKind::Directional if !has_sun => {
                let rot = Mat4::rot_y(n.rotation.y).mul(&Mat4::rot_x(n.rotation.x));
                let forward = rot.transform_dir(Vec3::new(0.0, 0.0, -1.0)).normalized();
                sun_dir = forward.scale(-1.0).normalized();
                sun_col = n.color;
                sun_int = n.light_intensity;
                has_sun = true;
            }
            LightKind::Point if pl_count < 6 => {
                let wp = proj.world_position(&n.id);
                point_lights[pl_count] = PointLightGpu {
                    pos_range: [wp.x, wp.y, wp.z, n.light_range.max(1.0)],
                    col_intensity: [n.color.r, n.color.g, n.color.b, n.light_intensity],
                };
                pl_count += 1;
            }
            _ => {}
        }
    }

    let light_eye = sun_dir.scale(32.0);
    let light_view = Mat4::look_at(light_eye, Vec3::ZERO, Vec3::UP);
    let light_proj = ortho_wgpu(-22.0, 22.0, -22.0, 22.0, 1.0, 72.0);
    let light_vp = light_proj.mul(&light_view);

    let mut flags = 0u32;
    if proj.world.shadows_enabled { flags |= 1; }
    if proj.world.aces_tonemap { flags |= 2; }
    if proj.world.show_stars { flags |= 4; }

    let frame_uniform = FrameUniforms {
        view_proj: to_col_major(&vp),
        inv_view_proj: to_col_major(&inv_vp),
        light_view_proj: to_col_major(&light_vp),
        cam_pos_time: [eye.x, eye.y, eye.z, time],
        sun_dir_intensity: [sun_dir.x, sun_dir.y, sun_dir.z, sun_int],
        sun_color_flags: [sun_col.r, sun_col.g, sun_col.b, flags as f32],
        sky_top_amb: [proj.world.sky_top.r, proj.world.sky_top.g, proj.world.sky_top.b, proj.world.ambient_strength],
        sky_bottom_fog: [proj.world.sky_bottom.r, proj.world.sky_bottom.g, proj.world.sky_bottom.b, proj.world.fog_density],
        fog_color_floor: [proj.world.fog_color.r, proj.world.fog_color.g, proj.world.fog_color.b, proj.world.floor_y.unwrap_or(0.0)],
        ambient_color_cnt: [proj.world.ambient_color.r, proj.world.ambient_color.g, proj.world.ambient_color.b, pl_count as f32],
        point_lights,
    };

    let render_3d = proj.mode != DimensionMode::Mode2D
        || proj.nodes.iter().any(|n| matches!(n.kind, NodeKind::Mesh3D | NodeKind::Light3D | NodeKind::Camera3D));

    let mut draw_calls = Vec::new();
    let mut tris_est = 0usize;
    if render_3d {
        for n in &proj.nodes {
            if !proj.is_effectively_visible(&n.id) || n.kind != NodeKind::Mesh3D {
                continue;
            }
            let model = proj.world_matrix(&n.id);
            let sec = n.secondary_color.unwrap_or_else(|| {
                Color::rgba(
                    (n.color.r * 0.78).clamp(0.0, 1.0),
                    (n.color.g * 0.84).clamp(0.0, 1.0),
                    (n.color.b * 0.92).clamp(0.0, 1.0),
                    n.color.a,
                )
            });
            let pat_bits: u32 = match n.pattern {
                MaterialPattern::Solid => 0,
                MaterialPattern::Checker => 1,
                MaterialPattern::Grid => 2,
                MaterialPattern::Stripes => 3,
                MaterialPattern::Frost => 4,
            };
            let mut obj_flags = pat_bits;
            if n.mesh == MeshShape::Terrain { obj_flags |= 16; }
            if n.unlit { obj_flags |= 32; }

            let key = mesh_key_for(n);
            let needs_snap = matches!(n.mesh, MeshShape::Terrain | MeshShape::CustomObj);
            tris_est += match n.mesh {
                MeshShape::Terrain => 8192,
                MeshShape::Sphere => 3072,
                MeshShape::Capsule | MeshShape::Torus => 2304,
                MeshShape::Rock => 1536,
                MeshShape::Tree => 800,
                MeshShape::Box => 768,
                _ => 256,
            };
            draw_calls.push(DrawCallData {
                key,
                uniform: ObjectUniforms {
                    model: to_col_major(&model),
                    color: [n.color.r, n.color.g, n.color.b, n.color.a],
                    secondary_color: [sec.r, sec.g, sec.b, sec.a],
                    pbr: [n.metallic, n.roughness, n.emissive, obj_flags as f32],
                    extra: [
                        n.position.y,
                        n.terrain_height,
                        if selected_id == Some(n.id.as_str()) { 1.0 } else { 0.0 },
                        0.0,
                    ],
                },
                cast_shadow: n.cast_shadow,
                node_snapshot: if needs_snap { Some(n.clone()) } else { None },
                live_mesh_rev: None,
            });
        }
    }

    let pkt = GpuFramePacket {
        width,
        height,
        frame_uniform,
        draw_calls,
        show_grid: show_grid && proj.world.show_grid && proj.mode != DimensionMode::Mode2D,
        render_3d,
        triangles_estimate: tris_est,
    };
    (pkt, vp, eye, fov_rad)
}

/// Build a dedicated 4x MSAA studio-lit GPU packet for the 3D Modeling & Sculpting workspace.
#[allow(clippy::too_many_arguments)]
pub fn build_modeler_packet(
    mesh: &EditableMesh,
    width: u32,
    height: u32,
    cam: EditorCamera,
    albedo: Color,
    metallic: f32,
    roughness: f32,
    show_grid: bool,
    time: f32,
) -> (GpuFramePacket, Mat4, Vec3) {
    let aspect = (width.max(1) as f32) / (height.max(1) as f32);
    let eye = cam.eye_3d();
    let view = Mat4::look_at(eye, cam.target, Vec3::UP);
    let proj_mat = perspective_wgpu(48.0_f32.to_radians(), aspect, 0.1, 160.0);
    let vp = proj_mat.mul(&view);
    let inv_vp = mat4_inverse(&vp).unwrap_or_else(Mat4::identity);

    let sun_dir = Vec3::new(0.55, 0.78, 0.45).normalized();
    let light_view = Mat4::look_at(sun_dir.scale(18.0), Vec3::ZERO, Vec3::UP);
    let light_proj = ortho_wgpu(-8.0, 8.0, -8.0, 8.0, 1.0, 42.0);
    let light_vp = light_proj.mul(&light_view);

    // 3-point studio rim & fill point lights for pro clay/sculpt readability
    let mut point_lights = [PointLightGpu { pos_range: [0.0; 4], col_intensity: [0.0; 4] }; 6];
    point_lights[0] = PointLightGpu { pos_range: [-5.5, 3.0, 4.5, 18.0], col_intensity: [0.42, 0.72, 1.0, 1.15] };
    point_lights[1] = PointLightGpu { pos_range: [4.5, 4.0, -5.5, 18.0], col_intensity: [1.0, 0.78, 0.58, 1.05] };

    let frame_uniform = FrameUniforms {
        view_proj: to_col_major(&vp),
        inv_view_proj: to_col_major(&inv_vp),
        light_view_proj: to_col_major(&light_vp),
        cam_pos_time: [eye.x, eye.y, eye.z, time],
        sun_dir_intensity: [sun_dir.x, sun_dir.y, sun_dir.z, 1.35],
        sun_color_flags: [1.0, 0.98, 0.96, 3.0], // shadows + ACES, no stars
        sky_top_amb: [0.07, 0.09, 0.13, 0.38],
        sky_bottom_fog: [0.12, 0.15, 0.21, 0.008],
        fog_color_floor: [0.10, 0.13, 0.18, -1.0],
        ambient_color_cnt: [0.75, 0.85, 0.98, 2.0],
        point_lights,
    };

    let data = std::sync::Arc::new(mesh.to_mesh_data());
    let draw_calls = vec![DrawCallData {
        key: MeshKey::LiveModel,
        uniform: ObjectUniforms {
            model: to_col_major(&Mat4::identity()),
            color: [albedo.r, albedo.g, albedo.b, 1.0],
            secondary_color: [albedo.r * 0.85, albedo.g * 0.85, albedo.b * 0.85, 1.0],
            pbr: [metallic, roughness, 0.0, 0.0],
            extra: [0.0, 1.0, 0.0, 0.0],
        },
        cast_shadow: true,
        node_snapshot: None,
        live_mesh_rev: Some((mesh.revision, data)),
    }];

    let pkt = GpuFramePacket {
        width,
        height,
        frame_uniform,
        draw_calls,
        show_grid,
        render_3d: true,
        triangles_estimate: mesh.tris.len(),
    };
    (pkt, vp, eye)
}

/// Compute a world-space camera ray through a viewport point `(px, py)` in `[0..w, 0..h]`.
pub fn viewport_ray(cam: EditorCamera, fov_deg: f32, w: f32, h: f32, px: f32, py: f32) -> (Vec3, Vec3) {
    let eye = cam.eye_3d();
    let view = Mat4::look_at(eye, cam.target, Vec3::UP);
    let focal = (h * 0.5) / (fov_deg.to_radians() * 0.5).tan();
    let dir_cam = Vec3::new((px - w * 0.5) / focal, (h * 0.5 - py) / focal, -1.0).normalized();
    let inv_r = [
        [view.m[0][0], view.m[1][0], view.m[2][0]],
        [view.m[0][1], view.m[1][1], view.m[2][1]],
        [view.m[0][2], view.m[1][2], view.m[2][2]],
    ];
    let dir_world = Vec3::new(
        inv_r[0][0] * dir_cam.x + inv_r[0][1] * dir_cam.y + inv_r[0][2] * dir_cam.z,
        inv_r[1][0] * dir_cam.x + inv_r[1][1] * dir_cam.y + inv_r[1][2] * dir_cam.z,
        inv_r[2][0] * dir_cam.x + inv_r[2][1] * dir_cam.y + inv_r[2][2] * dir_cam.z,
    )
    .normalized();
    (eye, dir_world)
}

/// Headless GPU offscreen render returning RGBA pixels (uses native Vulkan/DX12/Metal adapter!).
pub fn render_headless_gpu_rgba(
    proj: &Project,
    width: u32,
    height: u32,
    view_mode: RenderView,
    editor_cam: EditorCamera,
    show_grid: bool,
    time: f32,
) -> Option<Vec<u8>> {
    block_on_simple(async {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
                ..Default::default()
            })
            .await
            .ok()?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .ok()?;

        let mut renderer = GpuSceneRenderer::new(&device, wgpu::TextureFormat::Rgba8Unorm);
        let (pkt, _, _, _) = build_frame_packet(proj, width, height, view_mode, editor_cam, None, show_grid, time);

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("winter_headless") });
        renderer.render_packet(&device, &queue, &mut encoder, &pkt);

        let targets = renderer.targets.as_ref()?;
        let w = targets.width;
        let h = targets.height;
        let unpadded = w * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded = unpadded.div_ceil(align) * align;

        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("winter_readback"),
            size: (padded * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &targets.resolve_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        queue.submit(Some(encoder.finish()));

        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv().ok()?.ok()?;

        let data = slice.get_mapped_range().ok()?;
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for row in 0..h as usize {
            let start = row * padded as usize;
            rgba.extend_from_slice(&data[start..start + unpadded as usize]);
        }
        drop(data);
        readback.unmap();
        Some(rgba)
    })
}

fn block_on_simple<F: std::future::Future>(fut: F) -> F::Output {
    use std::sync::Arc;
    use std::task::{Context, Poll, Wake, Waker};
    struct ThreadWaker(std::thread::Thread);
    impl Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(ThreadWaker(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut fut = std::pin::pin!(fut);
    loop {
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(v) => return v,
            Poll::Pending => std::thread::park(),
        }
    }
}

fn create_obj_buffer(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, capacity: usize) -> (wgpu::Buffer, wgpu::BindGroup) {
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("winter_obj_uniforms"),
        size: (capacity * OBJ_STRIDE) as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("winter_obj_bg"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer: &buf,
                offset: 0,
                size: NonZeroU64::new(std::mem::size_of::<ObjectUniforms>() as u64),
            }),
        }],
    });
    (buf, bg)
}

fn upload_mesh(device: &wgpu::Device, data: &crate::mesh_gen::MeshData) -> GpuMesh {
    let vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("winter_vb"),
        contents: bytemuck::cast_slice(&data.vertices),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("winter_ib"),
        contents: bytemuck::cast_slice(&data.indices),
        usage: wgpu::BufferUsages::INDEX,
    });
    GpuMesh { vb, ib, index_count: data.indices.len() as u32 }
}

fn resolve_camera(proj: &Project, view_mode: RenderView, editor_cam: EditorCamera) -> (Vec3, Mat4, f32) {
    if view_mode == RenderView::GameCamera {
        if let Some(cam) = proj.nodes.iter().find(|n| proj.is_effectively_visible(&n.id) && n.kind == NodeKind::Camera3D) {
            let mat = proj.world_matrix(&cam.id);
            let eye = mat.transform_point(Vec3::ZERO);
            let rot = Mat4::rot_y(cam.rotation.y).mul(&Mat4::rot_x(cam.rotation.x));
            let forward = rot.transform_dir(Vec3::new(0.0, 0.0, -1.0)).normalized();
            return (eye, Mat4::look_at(eye, eye.add(forward), Vec3::UP), cam.fov_deg.clamp(25.0, 110.0).to_radians());
        }
    }
    let eye = editor_cam.eye_3d();
    (eye, Mat4::look_at(eye, editor_cam.target, Vec3::UP), 55.0_f32.to_radians())
}

fn to_col_major(m: &Mat4) -> [[f32; 4]; 4] {
    let mut out = [[0.0; 4]; 4];
    for c in 0..4 {
        for r in 0..4 {
            out[c][r] = m.m[r][c];
        }
    }
    out
}

fn perspective_wgpu(fov_y_rad: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1.0 / (fov_y_rad * 0.5).tan();
    Mat4 {
        m: [
            [f / aspect.max(0.01), 0.0, 0.0, 0.0],
            [0.0, f, 0.0, 0.0],
            [0.0, 0.0, far / (near - far), (near * far) / (near - far)],
            [0.0, 0.0, -1.0, 0.0],
        ],
    }
}

fn ortho_wgpu(left: f32, right: f32, bottom: f32, top: f32, near: f32, far: f32) -> Mat4 {
    let rl = right - left;
    let tb = top - bottom;
    let fn_ = far - near;
    Mat4 {
        m: [
            [2.0 / rl, 0.0, 0.0, -(right + left) / rl],
            [0.0, 2.0 / tb, 0.0, -(top + bottom) / tb],
            [0.0, 0.0, -1.0 / fn_, -near / fn_],
            [0.0, 0.0, 0.0, 1.0],
        ],
    }
}

fn mat4_inverse(mat: &Mat4) -> Option<Mat4> {
    let mut a = [[0.0_f64; 8]; 4];
    for r in 0..4 {
        for c in 0..4 {
            a[r][c] = mat.m[r][c] as f64;
        }
        a[r][r + 4] = 1.0;
    }
    for i in 0..4 {
        let mut pivot = i;
        for r in (i + 1)..4 {
            if a[r][i].abs() > a[pivot][i].abs() {
                pivot = r;
            }
        }
        if a[pivot][i].abs() < 1e-12 {
            return None;
        }
        a.swap(i, pivot);
        let div = a[i][i];
        for c in 0..8 {
            a[i][c] /= div;
        }
        for r in 0..4 {
            if r != i {
                let factor = a[r][i];
                for c in 0..8 {
                    a[r][c] -= factor * a[i][c];
                }
            }
        }
    }
    let mut out = [[0.0_f32; 4]; 4];
    for r in 0..4 {
        for c in 0..4 {
            out[r][c] = a[r][c + 4] as f32;
        }
    }
    Some(Mat4 { m: out })
}
