use super::renderer::ui_pipeline;
use wgpu::*;

pub(super) struct Ink {
    pub substrate: RenderPipeline,
    pub foreground: RenderPipeline,
    resolver: RenderPipeline,
    text_layout: BindGroupLayout,
    resolver_layout: BindGroupLayout,
    images: Option<Images>,
    index: usize,
}

struct Images {
    size: [u32; 2],
    background: TextureView,
    masks: [TextureView; 2],
    read: [BindGroup; 2],
    write: [BindGroup; 2],
}

fn textures_layout(device: &Device, count: u32) -> BindGroupLayout {
    let entries: Vec<_> = (0..count).map(|binding| BindGroupLayoutEntry {
        binding, visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: false },
            view_dimension: TextureViewDimension::D2, multisampled: false,
        }, count: None,
    }).collect();
    device.create_bind_group_layout(&BindGroupLayoutDescriptor { label: Some("ink samples"), entries: &entries })
}

fn bindings(device: &Device, layout: &BindGroupLayout, views: &[&TextureView]) -> BindGroup {
    let entries: Vec<_> = views.iter().enumerate().map(|(index, &view)| BindGroupEntry {
        binding: index as u32, resource: BindingResource::TextureView(view),
    }).collect();
    device.create_bind_group(&BindGroupDescriptor { label: Some("ink samples"), layout, entries: &entries })
}

impl Ink {
    pub fn new(device: &Device, uniforms: &BindGroupLayout, atlas: &BindGroupLayout, format: TextureFormat) -> Self {
        let text_layout = textures_layout(device, 2);
        let resolver_layout = textures_layout(device, 2);
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("liquid lettering"), source: ShaderSource::Wgsl(
                concat!(include_str!("egui.wgsl"), "\n", include_str!("adaptive_text.wgsl")).into()),
        });
        let substrate = ui_pipeline(device, &shader, &[uniforms, atlas], format, None, 1,
            if format.is_srgb() { "substrate_linear" } else { "substrate_gamma" });
        let foreground = ui_pipeline(device, &shader, &[uniforms, atlas, &text_layout], format, None, 1,
            if format.is_srgb() { "lettering_linear" } else { "lettering_gamma" });
        let decision = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("local text contrast"), source: ShaderSource::Wgsl(include_str!("ink_luminance.wgsl").into()),
        });
        let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: None, bind_group_layouts: &[&resolver_layout], push_constant_ranges: &[],
        });
        let resolver = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("local text contrast"), layout: Some(&layout),
            vertex: VertexState { module: &decision, entry_point: Some("quad"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(FragmentState { module: &decision,
                entry_point: Some(if format.is_srgb() { "from_linear" } else { "from_gamma" }),
                targets: &[Some(ColorTargetState { format: TextureFormat::R8Unorm, blend: None, write_mask: ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(), depth_stencil: None, multisample: Default::default(), multiview: None, cache: None,
        });
        Self { substrate, foreground, resolver, text_layout, resolver_layout, images: None, index: 0 }
    }

    pub fn resize(&mut self, device: &Device, size: [u32; 2], format: TextureFormat) {
        if self.images.as_ref().is_some_and(|images| images.size == size) { return; }
        let view = |dims: [u32; 2], format| device.create_texture(&TextureDescriptor {
            label: Some("local text contrast"), size: Extent3d { width: dims[0], height: dims[1], depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: TextureDimension::D2, format,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT, view_formats: &[],
        }).create_view(&Default::default());
        let background = view(size, format);
        let masks = std::array::from_fn(|_| view(size.map(|n| n.div_ceil(4)), TextureFormat::R8Unorm));
        let read = std::array::from_fn(|i| bindings(device, &self.text_layout, &[&masks[i], &background]));
        let write = std::array::from_fn(|i| bindings(device, &self.resolver_layout, &[&background, &masks[1-i]]));
        self.images = Some(Images { size, background, masks, read, write });
        self.index = 0;
    }

    pub fn background(&self) -> &TextureView { &self.images.as_ref().unwrap().background }
    pub fn map(&self) -> &BindGroup { &self.images.as_ref().unwrap().read[self.index] }
    pub fn resolve(&mut self, encoder: &mut CommandEncoder) {
        self.index = 1 - self.index;
        let images = self.images.as_ref().unwrap();
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("resolve local lettering"), color_attachments: &[Some(RenderPassColorAttachment {
                view: &images.masks[self.index], resolve_target: None,
                ops: Operations { load: LoadOp::Clear(Color::TRANSPARENT), store: StoreOp::Store },
            })], ..Default::default()
        });
        pass.set_pipeline(&self.resolver);
        pass.set_bind_group(0, &images.write[self.index], &[]);
        pass.draw(0..3, 0..1);
    }
}
