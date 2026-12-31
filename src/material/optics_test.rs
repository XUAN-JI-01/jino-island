//! Exercise the production shader and its real ABI on a local DX12 adapter.
use super::*;
#[test]
#[ignore = "requires a Windows GPU"]
fn liquid_gpu_125() {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::DX12,
        ..Default::default()
    });
    let adapter =
        pollster::block_on(instance.request_adapter(&Default::default())).expect("DX12 adapter");
    let (gpu, q) = pollster::block_on(adapter.request_device(&Default::default(), None)).unwrap();
    let io = Inputs::new(&gpu);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let pipeline = io.render_program(&gpu, shader_source(super::super::LIQUID_SHADER), format);
    let (w, h) = (512u32, 256u32);
    let size = wgpu::Extent3d {
        width: w,
        height: h,
        depth_or_array_layers: 1,
    };
    let texture = |usage| {
        gpu.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
    };
    let src = texture(wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING);
    let dst = texture(wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);
    let render = dst.create_view(&Default::default());
    let buf = gpu.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (w * h * 4) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let group = io.bind(&gpu, &src);
    let layout = wgpu::TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some(4 * w),
        rows_per_image: Some(h),
    };
    for (n, day) in [0., 1., 0., 1., 0., 1., 0., 1.].into_iter().enumerate() {
        let mut frame = Frame {
            capture: [0., 0., w as f32, h as f32],
            body: if n < 2 || n>=6 {
                [65., 92., 382., 72.]
            } else {
                [42., 24., 428., 208.]
            },
            shape: if n < 2 || n>=6 {
                [36., 0., 0., 0.]
            } else {
                [24., 1., 0., 0.]
            },
            env: [0., 0., if n < 2 || n>=6 { 2. } else { 1. }, 0.],
            motion: [0., day, 0., 0.],
            ..Default::default()
        };
        if n>=6 {
            frame.set_contour(crate::app::Contour([[191.,18.,60.,23.],[0.;4],[191.,4.,54.,if n==6 {1.} else {-1.}]]),1.);
        }
        frame.set_view(size, size, Dock::Top);
        q.write_buffer(&io.frame, 0, frame.uniform_bytes());
        let mut pixels = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let stripe = ((x + 2 * y) / 36) % 4;
                let c = match stripe {
                    0 => [39, 70, 121],
                    1 => [80, 161, 206],
                    2 => [127, 72, 138],
                    _ => [233, 142, 113],
                };
                for v in c {
                    pixels.push(if day > 0.5 {
                        131 + (v / 2) as u8
                    } else {
                        (v * 2 / 3) as u8
                    })
                }
                // Two extra frames simulate wallpaper-only fallback with desktop icons
                // supplied by DWM beneath the final premultiplied surface.
                pixels.push(if (4..6).contains(&n) { 64 } else { 255 });
            }
        }
        q.write_texture(src.as_image_copy(), &pixels, layout, size);
        let mut enc = gpu.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &render,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
        }
        enc.copy_texture_to_buffer(
            dst.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout,
            },
            size,
        );
        q.submit(Some(enc.finish()));
        let slice = buf.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            tx.send(r).unwrap();
        });
        let _ = gpu.poll(wgpu::Maintain::Wait);
        rx.recv().unwrap().unwrap();
        {
            let bytes = slice.get_mapped_range();
            assert_eq!(bytes[3], 0);
            if n>=6 {
                let alpha=|x:usize,y:usize|bytes[(y*w as usize+x)*4+3];
                let (free,fixed)=if n==6 {(79,174)}else{(174,79)};
                assert!(alpha(256,free)>200, "crest missing");
                assert_eq!(alpha(256,fixed),0);
                assert_eq!(alpha(120,free),0);
            }
            let center_alpha = bytes[((h / 2 * w + w / 2) * 4 + 3) as usize];
            if (4..6).contains(&n) {
                assert!((70..=145).contains(&center_alpha), "desktop was obscured: {center_alpha}");
            } else {
                assert_eq!(center_alpha, 255);
            }
            for (out, layer) in pixels.chunks_exact_mut(4).zip(bytes.chunks_exact(4)) {
                for k in 0..3 {
                    out[k] = layer[k].saturating_add(
                        (u16::from(out[k]) * (255 - u16::from(layer[3])) / 255) as u8,
                    );
                }
            }
        }
        buf.unmap();
        if let Some(dir) = std::env::var_os("JINO_STATUS_SHOTS") {
            image::save_buffer(
                std::path::Path::new(&dir).join(format!("lens-{n}.png")),
                &pixels,
                w,
                h,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
    }
}
