//! Upload only the sampled desktop tile. A single sampled texture serves nearby animation
//! sizes; the shader receives both its allocation and the occupied rectangle.
use super::{CleanPlate, ScreenRect};
use crate::model::Dock;
use bytemuck::{Pod, Zeroable};
use eframe::{egui, egui_wgpu, wgpu};
use std::num::NonZeroU64;

const PRELUDE: &str = include_str!("prelude.wgsl");
pub(super) const DEBUG_SHADER: &str = include_str!("debug.wgsl");

type Vector = [f32; 4];
type Controls = [Vector; 16];
/// Material ABI v1. Offsets of these lanes are verified against Naga's WGSL layout.
#[repr(C, align(16))]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub(super) struct Frame {
    pub capture: Vector,
    pub body: Vector,
    pub shape: Vector,
    pub notch: Vector,
    pub env: Vector,
    pub tint: Vector,
    pub tex: Vector,
    pub count: [u32; 4],
    pub ctl_rect: Controls,
    pub ctl_shape: Controls,
    pub ctl_spring: Controls,
    pub params: [Vector; 8],
    pub motion: Vector,
    pub badge: Vector,
    pub source_rail: Vector,
    pub source_disks: Vector,
}
impl Frame {
    // Auxiliary capsules do not register optical button lenses. Use the last
    // three idle lanes only on those frames, preserving the public 1088-byte ABI.
    pub(super) fn set_contour(&mut self, contour: crate::app::Contour, scale: f32) {
        if self.count[0] != 0 || !contour.active() {return;}
        for (dst, row) in self.ctl_rect[13..].iter_mut().zip(contour.0) {
            *dst=row.map(|v|v*scale);
        }
        self.ctl_rect[15][3]=contour.0[2][3];
    }
    fn uniform_bytes(&mut self) -> &[u8] {
        let [controls, edge, _, _] = self.count;
        self.count = [controls, edge, 0, 0];
        for pad in [&mut self.notch[3], &mut self.motion[3]] {
            *pad = 0.;
        }
        bytemuck::bytes_of(self)
    }
    fn set_view(&mut self, tile: wgpu::Extent3d, capacity: wgpu::Extent3d, dock: Dock) {
        self.tex = [
            capacity.width as f32,
            capacity.height as f32,
            tile.width as f32,
            tile.height as f32,
        ];
        self.count[1] = match dock {
            Dock::Left => 1,
            Dock::Right => 2,
            Dock::Top => 0,
            Dock::Bottom => 3,
        };
    }
}

fn shader_source(body: &str) -> String {
    let mut combined = String::with_capacity(PRELUDE.len() + 1 + body.len());
    combined.push_str(PRELUDE);
    combined.push('\n');
    combined.push_str(body);
    combined
}
fn validate_shader(source: &str) -> Result<wgpu::naga::Module, String> {
    use wgpu::naga::{
        self,
        valid::{Capabilities, ValidationFlags, Validator},
    };
    let module = naga::front::wgsl::parse_str(source).map_err(|e| e.emit_to_string(source))?;
    let entry_ok = module.entry_points.len() == 2
        && module.entry_points.iter().all(|e| {
            matches!(
                (e.name.as_str(), e.stage),
                ("daozai_vs", naga::ShaderStage::Vertex)
                    | ("daozai_fs", naga::ShaderStage::Fragment)
            )
        });
    if !entry_ok {
        return Err("材质不得声明额外的着色器入口".into());
    }
    let globals = &module.global_variables;
    for (id, var) in globals.iter() {
        let Some(binding) = var.binding.as_ref() else {
            continue;
        };
        if !globals
            .get_span(id)
            .to_range()
            .is_some_and(|range| range.end <= PRELUDE.len())
        {
            return Err(format!(
                "材质无法设置接口外的 @group({}) @binding({})",
                binding.group, binding.binding
            ));
        }
    }
    Validator::new(ValidationFlags::all(), Capabilities::empty())
        .validate(&module)
        .map_err(|e| e.emit_to_string(source))?;
    Ok(module)
}

fn device_operation<T>(gpu: &wgpu::Device, perform: impl FnOnce() -> T) -> Result<T, String> {
    // wgpu uses separate error classes. Drain every scope before surfacing the first failure.
    let guards = [
        wgpu::ErrorFilter::OutOfMemory,
        wgpu::ErrorFilter::Internal,
        wgpu::ErrorFilter::Validation,
    ];
    for scope in guards {
        gpu.push_error_scope(scope);
    }
    let value = perform();
    let mut issue = None;
    for _ in guards {
        if let Some(error) = pollster::block_on(gpu.pop_error_scope()) {
            issue.get_or_insert_with(|| error.to_string());
        }
    }
    match issue {
        Some(e) => Err(e),
        None => Ok(value),
    }
}

struct Inputs {
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    frame: wgpu::Buffer,
}
impl Inputs {
    fn new(gpu: &wgpu::Device) -> Self {
        let bytes = size_of::<Frame>() as u64;
        let kinds = [
            wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: NonZeroU64::new(bytes),
            },
            wgpu::BindingType::Texture {
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
            },
            wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        ];
        let entries = std::array::from_fn::<_, 3, _>(|i| wgpu::BindGroupLayoutEntry {
            binding: i as u32,
            ty: kinds[i],
            visibility: wgpu::ShaderStages::FRAGMENT,
            count: None,
        });
        let layout = gpu.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Dabai material inputs"),
            entries: &entries,
        });
        let sampler = gpu.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Dabai linear backdrop"),
            min_filter: wgpu::FilterMode::Linear,
            mag_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let frame = gpu.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Dabai surface frame"),
            size: bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::UNIFORM,
            mapped_at_creation: false,
        });
        Self {
            layout,
            sampler,
            frame,
        }
    }
    fn bind(&self, gpu: &wgpu::Device, texture: &wgpu::Texture) -> wgpu::BindGroup {
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let resources = [
            self.frame.as_entire_binding(),
            wgpu::BindingResource::TextureView(&view),
            wgpu::BindingResource::Sampler(&self.sampler),
        ];
        let fields = std::array::from_fn::<_, 3, _>(|i| wgpu::BindGroupEntry {
            binding: i as u32,
            resource: resources[i].clone(),
        });
        gpu.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Dabai material tile"),
            layout: &self.layout,
            entries: &fields,
        })
    }
    fn render_program(
        &self,
        gpu: &wgpu::Device,
        source: String,
        format: wgpu::TextureFormat,
    ) -> wgpu::RenderPipeline {
        let module = gpu.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Dabai material WGSL"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let layout = gpu.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Dabai surface program layout"),
            bind_group_layouts: &[&self.layout],
            push_constant_ranges: &[],
        });
        let color = [Some(wgpu::ColorTargetState {
            format,
            write_mask: wgpu::ColorWrites::ALL,
            blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        })];
        let constants = [(
            "daozai_srgb_target".into(),
            if format.is_srgb() { 1. } else { 0. },
        )]
        .into_iter()
        .collect();
        let vertex = wgpu::VertexState {
            entry_point: Some("daozai_vs"),
            module: &module,
            compilation_options: Default::default(),
            buffers: &[],
        };
        let fragment = wgpu::FragmentState {
            entry_point: Some("daozai_fs"),
            module: &module,
            targets: &color,
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: &constants,
                ..Default::default()
            },
        };
        gpu.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Dabai premultiplied material"),
            layout: Some(&layout),
            vertex,
            fragment: Some(fragment),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        })
    }
}

fn bitmap_extent(rect: ScreenRect, bytes: usize, limit: u32) -> Result<wgpu::Extent3d, String> {
    let width = u32::try_from(rect.width).ok();
    let height = u32::try_from(rect.height).ok();
    let fits = width
        .zip(height)
        .filter(|(w, h)| (1..=limit).contains(w) && (1..=limit).contains(h));
    if let Some((w, h)) = fits {
        if u64::from(w) * u64::from(h) == (bytes / 4) as u64 && bytes % 4 == 0 {
            return Ok(wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            });
        }
    }
    Err("桌面采样区域的尺寸或像素数据无效".into())
}
fn allocation(
    tile: wgpu::Extent3d,
    limit: u32,
    previous: Option<wgpu::Extent3d>,
) -> wgpu::Extent3d {
    let old = previous.map(|s| [s.width, s.height]);
    let [width, height] = super::backdrop::texture_capacity([tile.width, tile.height], limit, old);
    wgpu::Extent3d {
        width,
        height,
        ..tile
    }
}
struct Tile {
    image: wgpu::Texture,
    bind: wgpu::BindGroup,
    // The same capture revision may move to a different pixel rectangle.
    stamp: Option<(u64, ScreenRect)>,
}
impl Tile {
    fn new(gpu: &wgpu::Device, inputs: &Inputs, size: wgpu::Extent3d) -> Self {
        let image = gpu.create_texture(&wgpu::TextureDescriptor {
            label: Some("Dabai BGRA backdrop tile"),
            size,
            dimension: wgpu::TextureDimension::D2,
            mip_level_count: 1,
            sample_count: 1,
            format: wgpu::TextureFormat::Bgra8Unorm,
            usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let bind = inputs.bind(gpu, &image);
        Self {
            image,
            bind,
            stamp: None,
        }
    }
}
pub(super) struct Pipeline {
    device: wgpu::Device,
    queue: wgpu::Queue,
    program: wgpu::RenderPipeline,
    inputs: Inputs,
    tile: Option<Tile>,
    limit: u32,
}
impl Pipeline {
    pub(super) fn new(state: &egui_wgpu::RenderState, body: &str) -> Result<Self, String> {
        let source = shader_source(body);
        validate_shader(&source)?;
        device_operation(&state.device, || {
            let gpu = &state.device;
            let inputs = Inputs::new(gpu);
            let program = inputs.render_program(gpu, source, state.target_format);
            Self {
                device: gpu.clone(),
                queue: state.queue.clone(),
                program,
                inputs,
                tile: None,
                limit: gpu.limits().max_texture_dimension_2d,
            }
        })
    }
    pub(super) fn clear_backdrop(&mut self) {
        self.tile = None;
    }
    pub(super) fn callback(
        &mut self,
        clip: egui::Rect,
        mut frame: Frame,
        plate: &CleanPlate,
        dock: Dock,
    ) -> Result<egui::Shape, String> {
        let screen = plate.geometry.screen;
        let extent = bitmap_extent(screen, plate.bgra.len(), self.limit)?;
        let old = self.tile.as_ref().map(|t| t.image.size());
        let capacity = allocation(extent, self.limit, old);
        frame.set_view(extent, capacity, dock);
        let revision = (plate.revision, screen);
        let result = device_operation(&self.device, || {
            let surface = if old != Some(capacity) {
                self.tile
                    .insert(Tile::new(&self.device, &self.inputs, capacity))
            } else {
                self.tile.as_mut().expect("matching texture already exists")
            };
            if surface.stamp != Some(revision) {
                let rows = wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    rows_per_image: Some(extent.height),
                    bytes_per_row: Some(extent.width * 4),
                };
                self.queue
                    .write_texture(surface.image.as_image_copy(), &plate.bgra, rows, extent);
            }
            self.queue
                .write_buffer(&self.inputs.frame, 0, frame.uniform_bytes());
            surface.bind.clone()
        });
        let bind = match result {
            Ok(bind) => bind,
            Err(error) => {
                self.clear_backdrop();
                return Err(error);
            }
        };
        if let Some(surface) = &mut self.tile {
            surface.stamp = Some(revision);
        }
        let draw = Draw {
            pipeline: self.program.clone(),
            bind,
        };
        Ok(egui_wgpu::Callback::new_paint_callback(clip, draw).into())
    }
}
struct Draw {
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
}
impl egui_wgpu::CallbackTrait for Draw {
    fn paint(
        &self,
        _: egui::epaint::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        _: &egui_wgpu::CallbackResources,
    ) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.draw(0..3, 0..1);
    }
}
#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/compat_v305/material_pipeline.rs"
));

#[cfg(test)]
mod allocation_tests {
    use super::*;
    #[test]
    fn nearby_animation_sizes_share_a_tile_and_a_closed_card_releases_its_large_tile() {
        let size = |w, h| wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let first = allocation(size(422, 205), 8192, None);
        assert_eq!(first, size(448, 208));
        assert_eq!(allocation(size(425, 206), 8192, Some(first)), first);
        let collapsed = allocation(size(351, 35), 8192, Some(first));
        assert_eq!(collapsed, size(352, 40));
        assert_eq!(allocation(size(8191, 8191), 8191, None), size(8191, 8191));
    }
}

#[cfg(test)]
#[test]
fn liquid_program_125(){
    validate_shader(&shader_source(super::LIQUID_SHADER)).unwrap();
}
#[cfg(test)]
#[path="optics_test.rs"]
mod optics_test;

#[test]
fn contour_uses_only_idle_lanes_and_preserves_material_abi(){
    let shape=crate::app::Contour([[48.,7.,34.,15.],[0.;4],[48.,2.,40.,-1.]]);
    let mut f=Frame::default();
    f.set_contour(shape,1.5);
    assert_eq!(f.ctl_rect[13],[72.,10.5,51.,22.5]);
    assert_eq!(f.ctl_rect[15],[72.,3.,60.,-1.]);
    assert_eq!(f.uniform_bytes().len(),1088);
    let mut buttons=Frame::default();
    buttons.count[0]=16;
    buttons.ctl_rect[15]=[1.,2.,3.,4.];
    buttons.set_contour(shape,1.25);
    assert_eq!(buttons.ctl_rect[15],[1.,2.,3.,4.]);
}
