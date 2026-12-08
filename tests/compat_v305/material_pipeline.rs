// Retained V3.0.5 material-interface and GPU regression fixtures. Original MIT notice applies.
#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{align_of, offset_of};

    const LIQUID_GLASS_SHADER: &str = super::super::LIQUID_SHADER;

    #[test]
    fn liquid_glass_shader_validates_with_the_material_prelude() {
        validate_shader(&format!("{PRELUDE}\n{LIQUID_GLASS_SHADER}")).unwrap();
    }

    #[test]
    fn debug_shader_validates_and_matches_rust_frame_layout() {
        let module = validate_shader(&format!("{PRELUDE}\n{DEBUG_SHADER}")).unwrap();
        let frame_type = module
            .types
            .iter()
            .find(|(_, ty)| ty.name.as_deref() == Some("Frame"))
            .unwrap()
            .1;
        let wgpu::naga::TypeInner::Struct { members, span } = &frame_type.inner else {
            panic!("Frame 必须是 WGSL 结构体");
        };
        let rust = [
            ("capture", offset_of!(Frame, capture)),
            ("body", offset_of!(Frame, body)),
            ("shape", offset_of!(Frame, shape)),
            ("notch", offset_of!(Frame, notch)),
            ("env", offset_of!(Frame, env)),
            ("tint", offset_of!(Frame, tint)),
            ("tex", offset_of!(Frame, tex)),
            ("count", offset_of!(Frame, count)),
            ("ctl_rect", offset_of!(Frame, ctl_rect)),
            ("ctl_shape", offset_of!(Frame, ctl_shape)),
            ("ctl_spring", offset_of!(Frame, ctl_spring)),
            ("params", offset_of!(Frame, params)),
            ("motion", offset_of!(Frame, motion)),
            ("badge", offset_of!(Frame, badge)),
            ("source_rail", offset_of!(Frame, source_rail)),
            ("source_disks", offset_of!(Frame, source_disks)),
        ];
        assert_eq!(align_of::<Frame>(), 16);
        assert_eq!(offset_of!(Frame, motion), 1024);
        assert_eq!(size_of::<Frame>(), 1088);
        assert_eq!(*span as usize, size_of::<Frame>());
        assert_eq!(members.len(), rust.len());
        for (member, (name, offset)) in members.iter().zip(rust) {
            assert_eq!(member.name.as_deref(), Some(name));
            assert_eq!(member.offset as usize, offset, "{name}");
            assert_eq!(offset % 16, 0, "{name}");
        }
    }

    #[test]
    fn malformed_material_returns_an_error() {
        for invalid in [
            "fn material(i : MaterialIn) -> vec4<f32> { return ; }",
            "fn material(i : MaterialIn) -> vec3<f32> { return vec3<f32>(0.0); }",
        ] {
            assert!(validate_shader(&format!("{PRELUDE}\n{invalid}")).is_err());
        }
    }

    #[test]
    fn material_rejects_binding_outside_the_interface_even_when_unused() {
        for (group, binding) in [(0, 3), (1, 0), (0, 0)] {
            for result in ["extra", "vec4<f32>(0.0)"] {
                let source = format!(
                    "{PRELUDE}\n@group({group}) @binding({binding}) var<uniform> extra : vec4<f32>;\n\
                    fn material(i : MaterialIn) -> vec4<f32> {{ return {result}; }}"
                );
                let error = validate_shader(&source).expect_err("接口外的资源声明应被拒绝");
                assert!(
                    error.contains(&format!("@group({group}) @binding({binding})")),
                    "{error}"
                );
            }
        }
    }

    #[test]
    fn material_rejects_plugin_entry_points() {
        for entry in [
            "@vertex fn extra() -> @builtin(position) vec4<f32> { return vec4<f32>(0.0); }",
            "@fragment fn extra() -> @location(0) vec4<f32> { return vec4<f32>(0.0); }",
            "@compute @workgroup_size(1) fn extra() {}",
        ] {
            let error = validate_shader(&format!("{PRELUDE}\n{DEBUG_SHADER}\n{entry}"))
                .expect_err("插件入口应被拒绝");
            assert!(error.contains("材质不得声明"), "{error}");
        }
        validate_shader(&format!(
            "{PRELUDE}\n{DEBUG_SHADER}\n/* @vertex @binding(3) */"
        ))
        .unwrap();
    }

    #[test]
    fn material_uniform_reserved_fields_are_zero_on_upload() {
        let mut frame = Frame {
            notch: [4.0, 8.0, 1.0, 99.0],
            count: [7, 3, 13, 15],
            motion: [-1.0, 0.75, 0.36, 31.0],
            ..Default::default()
        };
        let uploaded = bytemuck::from_bytes::<Frame>(frame.uniform_bytes());
        assert_eq!(uploaded.notch, [4.0, 8.0, 1.0, 0.0]);
        assert_eq!(uploaded.count, [7, 3, 0, 0]);
        assert_eq!(uploaded.motion, [-1.0, 0.75, 0.36, 0.0]);
    }

    const SIDE: u32 = 64;

    fn dx12_state() -> egui_wgpu::RenderState {
        let mut config = egui_wgpu::WgpuConfiguration::default();
        let egui_wgpu::WgpuSetup::CreateNew(setup) = &mut config.wgpu_setup else {
            unreachable!();
        };
        setup.instance_descriptor.backends = wgpu::Backends::DX12;
        let instance = wgpu::Instance::new(&setup.instance_descriptor);
        pollster::block_on(egui_wgpu::RenderState::create(
            &config, &instance, None, None, 1, false,
        ))
        .unwrap()
    }

    fn render_pixels(
        state: &egui_wgpu::RenderState,
        capture: egui::Rect,
        shape: egui::Shape,
    ) -> Vec<u8> {
        let primitive = match shape {
            egui::Shape::Callback(callback) => egui::epaint::Primitive::Callback(callback),
            _ => unreachable!(),
        };
        render_scene(state, capture, &[egui::ClippedPrimitive { clip_rect: capture, primitive }])
    }

    fn render_scene(state: &egui_wgpu::RenderState, capture: egui::Rect, paint: &[egui::ClippedPrimitive]) -> Vec<u8> {
        let width = capture.width().round() as u32;
        let height = capture.height().round() as u32;
        assert_eq!((width * 4) % wgpu::COPY_BYTES_PER_ROW_ALIGNMENT, 0);
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let target = state.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: state.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let staging = state.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (width * height * 4) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let mut encoder = state.device.create_command_encoder(&Default::default());
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [width, height],
            pixels_per_point: 1.0,
        };
        let mut renderer = state.renderer.write();
        renderer.update_buffers(&state.device, &state.queue, &mut encoder, paint, &screen);
        renderer.prepare_adaptive_ink(&state.device, &mut encoder, paint, &screen, wgpu::Color::TRANSPARENT);
        let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        renderer.render(&mut pass.forget_lifetime(), paint, &screen);
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: Some(height),
                },
            },
            size,
        );
        state.queue.submit([encoder.finish()]);
        let (send, receive) = std::sync::mpsc::channel();
        let slice = staging.slice(..);
        slice.map_async(wgpu::MapMode::Read, move |result| {
            send.send(result).unwrap();
        });
        let _ = state.device.poll(wgpu::Maintain::Wait);
        receive.recv().unwrap().unwrap();
        let pixels = slice.get_mapped_range().to_vec();
        staging.unmap();
        pixels
    }

    #[test]
    #[ignore = "Requires a Direct3D 12 device"]
    fn white_titlebar_preserves_dark_card_pixels_across_page_palette_changes() {
        let state = dx12_state();
        let mut glass = Pipeline::new(&state, LIQUID_GLASS_SHADER).unwrap();
        let (width, height) = (512u32, 264u32);
        let capture = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width as f32, height as f32));
        let geometry = super::super::Geometry::from_rects(capture.shrink(4.), capture, (0, 0), 1.).unwrap();
        let mut bgra = Vec::new();
        for y in 0..height { for _ in 0..width {
            bgra.extend_from_slice(if y < 82 { &[244, 244, 244, 255] } else { &[48, 35, 25, 255] });
        }}
        let plate = CleanPlate { geometry, bgra, brightness: 0.39, revision: 1 };
        let mut baseline = None;
        for light in [1., 0., 1., 0.] {
            let frame = Frame { capture: [0., 0., width as f32, height as f32], body: geometry.body,
                shape: [16., 1., -1., -1.], env: [0., light, 1., 1.], motion: [0., light, 0., 0.],
                ..Default::default() };
            let drawn = render_pixels(&state, capture, glass.callback(capture, frame, &plate, Dock::Top).unwrap());
            let pixel = |y: usize| &drawn[(y * width as usize + 240) * 4..][..4];
            assert!(pixel(38)[1] > 211, "lost title bar: {:?}", pixel(38));
            assert!(pixel(180)[1] < 54, "dark body washed out: {:?}", pixel(180));
            if let Some(first) = &baseline {
                assert!(first == &drawn, "a page-level palette change altered a stationary optical surface");
            } else {
                eprintln!("sampled title {:?}, body {:?}", pixel(38), pixel(180));
                baseline = Some(drawn);
            }
        }
    }

    #[test]
    #[ignore = "Requires a Direct3D 12 device"]
    fn capsule_lens_refracts_only_inside_its_outline() {
        let state = dx12_state();
        let mut glass = Pipeline::new(&state, LIQUID_GLASS_SHADER).unwrap();
        let input = std::env::var_os("CAPSULE_OPTICS_INPUT")
            .map(|path| image::open(path).unwrap().into_rgba8());
        let (w, h) = input.as_ref().map_or((640, 244), |image| image.dimensions());
        let capture = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w as f32, h as f32));
        let size = std::env::var("CAPSULE_OPTICS_SIZE").ok().map(|size| {
            let (width, height) = size.split_once(',').unwrap();
            egui::vec2(width.parse().unwrap(), height.parse().unwrap())
        });
        let body = egui::Rect::from_center_size(capture.center(), size.unwrap_or(egui::vec2(450.0, 138.0)));
        let radius = size.map_or(64.0, |s| s.y * 0.5);
        let geometry = super::super::Geometry::from_rects(body, capture, (0,0), 1.0).unwrap();
        // A generated optical test plate makes refraction measurable without reading a desktop.
        let mut bgra = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                if let Some(image) = &input {
                    let [r, g, b, _] = image.get_pixel(x, y).0;
                    bgra.extend_from_slice(&[b, g, r, 255]);
                    continue;
                }
                let line = x as f32 + y as f32 * 0.40 - w as f32 * 0.57;
                let beam = (-(line / 26.0).powi(2)).exp();
                let glint = (-((line - 6.0) / 2.3).powi(2)).exp();
                let side = 1.0 / (1.0 + (-line / 37.0).exp());
                let ramp = y as f32 / h as f32;
                let r = 21.0 + 23.0 * side + 34.0 * beam + 120.0 * glint;
                let g = 30.0 + 35.0 * side + 83.0 * beam + 65.0 * glint + 10.0 * ramp;
                let b = 69.0 + 26.0 * side + 89.0 * beam + 26.0 * glint;
                bgra.extend_from_slice(&[b as u8, g as u8, r as u8, 255]);
            }
        }
        let frame = Frame { capture: [0.0,0.0,w as f32,h as f32], body: geometry.body,
            shape: [radius,1.0,-1.0,-1.0], env: [0.0,0.25,1.0,1.0], ..Default::default() };
        let plate = CleanPlate { geometry, bgra, brightness: 0.25, revision: 1 };
        let draw = glass.callback(capture, frame, &plate, Dock::Top).unwrap();
        let rendered = render_pixels(&state, capture, draw);
        assert_eq!(rendered[3], 0);
        let mut shifted = 0;
        let mut composed = Vec::with_capacity(rendered.len());
        for (overlay, source) in rendered.chunks_exact(4).zip(plate.bgra.chunks_exact(4)) {
            let alpha = overlay[3] as f32 / 255.0;
            if alpha == 1.0 && overlay[1].abs_diff(source[1]) > 16 { shifted += 1; }
            for (i, j) in [(0,2),(1,1),(2,0)] {
                composed.push((overlay[i] as f32 + source[j] as f32 * (1.0-alpha)).min(255.0) as u8);
            }
            composed.push(255);
        }
        assert!(shifted > 500, "fixture must visibly bend through the lens ({shifted} pixels)");
        if let Some(save) = std::env::var_os("CAPSULE_OPTICS_PREVIEW") {
            image::save_buffer(save, &composed, w, h, image::ColorType::Rgba8).unwrap();
        }
    }

    #[test]
    #[ignore = "Requires a Direct3D 12 device"]
    fn detached_notification_gets_glass_and_leaves_the_gap_clear() {
        let state = dx12_state();
        let mut glass = Pipeline::new(&state, LIQUID_GLASS_SHADER).unwrap();
        let capture = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(128., 64.));
        let body = egui::Rect::from_min_size(egui::pos2(5., 14.), egui::vec2(69., 36.));
        let geometry = super::super::Geometry::from_rects(body, capture, (0, 0), 1.).unwrap();
        let frame = Frame {
            capture: [0., 0., 128., 64.], body: geometry.body, badge: [86., 16., 32., 32.],
            shape: [18., 1., -1., -1.], env: [0., 0.4, 1., 1.], ..Default::default()
        };
        let mut plate = CleanPlate { geometry, bgra: [84, 64, 40, 255].repeat(128*64), brightness: 0.4, revision: 1 };
        let mut draw = |plate: &CleanPlate| render_pixels(&state, capture, glass.callback(capture, frame, plate, Dock::Top).unwrap());
        let dark = draw(&plate);
        plate.bgra = [205, 225, 250, 255].repeat(128*64);
        plate.revision += 1;
        let light = draw(&plate);
        for pixels in [&dark, &light] {
            assert_eq!(pixels[(32*128+80)*4+3], 0);
            assert!(pixels[(32*128+102)*4+3] > 240);
        }
        assert!(dark[(32*128+102)*4].abs_diff(light[(32*128+102)*4]) > 20);
    }

    #[test]
    #[ignore = "Requires a Direct3D 12 device"]
    fn source_disks_share_capsule_optics_without_filling_the_gaps() {
        use crate::activity_indicators::Circle;
        use super::super::{Geometry, Layer};

        let state = dx12_state();
        let mut glass = Pipeline::new(&state, LIQUID_GLASS_SHADER).unwrap();
        let ctx = egui::Context::default();
        let canvas = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(256., 128.));
        let body = egui::Rect::from_center_size(egui::pos2(60., 54.), egui::vec2(80., 36.));
        for step in [egui::vec2(38., 0.), egui::vec2(0., -38.)] {
            let first = if step.y == 0. { egui::pos2(126., 54.) } else { egui::pos2(188., 102.) };
            let circles: Vec<_> = (0..3).map(|index| Circle {
                bounds: egui::Rect::from_center_size(first + step * index as f32, egui::Vec2::splat(26.)),
                index, overflow: index == 2,
            }).collect();
            let _ = ctx.run(Default::default(), |ctx| {
                let layer = Layer::reserve(&ctx.layer_painter(egui::LayerId::background()), canvas, body,
                    None, &circles, 18., 0., None, Dock::Top, None, egui::Shape::Noop);
                assert!(circles.iter().all(|s| layer.capture.contains_rect(s.bounds)));
                let geometry = Geometry::from_rects(body, canvas, (0, 0), 1.).unwrap();
                let frame = layer.uniform(geometry, 1., None, [0.,0.5,1.,1.], [0.;4], [0.;4],
                    Default::default(), &Default::default());
                let mut plate = CleanPlate { geometry, bgra: [40,35,35,255].repeat(256*128), brightness: 0.5, revision: 1 };
                let mut draw = |plate: &CleanPlate| render_pixels(&state, canvas, glass.callback(canvas, frame, plate, Dock::Top).unwrap());
                let dark = draw(&plate);
                plate.bgra = [212,224,236,255].repeat(256*128); plate.revision += 1;
                let light = draw(&plate);
                let at = |p: egui::Pos2| 4 * (p.y as usize * 256 + p.x as usize);
                for pixels in [&dark, &light] {
                    for disk in &circles {
                        let i = at(disk.bounds.center());
                        assert!(pixels[i+3] > 245);
                        for channel in 0..3 {
                            assert!(pixels[i+channel].abs_diff(pixels[at(body.center())+channel]) < 4);
                        }
                    }
                    for pair in circles.windows(2) {
                        let gap = pair[0].bounds.center() + step * 0.5;
                        assert_eq!(pixels[at(gap)+3], 0);
                    }
                }
                assert!(light[at(first)].abs_diff(dark[at(first)]) > 20);
            });
        }
    }

    #[test]
    #[ignore = "Requires a Direct3D 12 device"]
    fn capsule_optics_respond_to_controls_and_motion() {
        let state = dx12_state();
        let mut glass = Pipeline::new(&state, LIQUID_GLASS_SHADER).unwrap();
        let capture = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(128.0, 64.0));
        let body = egui::Rect::from_min_size(egui::pos2(8.0, 10.0), egui::vec2(112.0, 44.0));
        let geometry = super::super::Geometry::from_rects(body, capture, (0, 0), 1.0).unwrap();
        let mut bgra = Vec::with_capacity(128 * 64 * 4);
        for y in 0..64 {
            for x in 0..128 {
                let v = if (x + y / 2) % 16 < 8 { 55 } else { 155 };
                bgra.extend_from_slice(&[v, v / 2 + 40, v, 255]);
            }
        }
        let base = Frame {
            capture: [0.0, 0.0, 128.0, 64.0], body: geometry.body,
            shape: [18.0, 1.0, -1.0, -1.0], env: [0.0, 0.44, 1.0, 1.0],
            ..Default::default()
        };
        let plate = CleanPlate { geometry, bgra, brightness: 0.44, revision: 1 };
        let mut draw = |frame| render_pixels(&state, capture, glass.callback(capture, frame, &plate, Dock::Top).unwrap());
        let calm = draw(base);
        let mut control = base;
        control.count[0] = 1;
        control.ctl_rect[0] = [40.0, 23.0, 45.0, 18.0];
        control.ctl_shape[0] = [9.0, 1.0, 1.0, 1.0];
        control.ctl_spring[0] = [2.0, 0.5, 1.10, 4.0];
        let mut motion = base;
        motion.motion[2] = 1.0;
        for (name, pixels) in [("pressed control", draw(control)), ("moving capsule", draw(motion))] {
            let mut changed = 0;
            for (a, b) in calm.chunks_exact(4).zip(pixels.chunks_exact(4)) {
                assert_eq!(a[3], b[3], "{name} changed the outer silhouette");
                if (0..3).any(|c| a[c].abs_diff(b[c]) > 3) { changed += 1; }
            }
            assert!(changed > 100, "{name} changed only {changed} pixels");
        }
    }

    #[test]
    #[ignore = "需要本机 Direct3D 12，显式运行离屏像素检查"]
    fn dabai_glass_contrast_on_light_dark_and_busy_desktops() {
        let state=dx12_state();
        let before=std::env::var_os("DABAI_GLASS_BASELINE").map(|file|std::fs::read_to_string(file).unwrap());
        let mut glass=Pipeline::new(&state,before.as_deref().unwrap_or(LIQUID_GLASS_SHADER)).unwrap();
        let (w,h)=(640u32,214u32);
        let capture=egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(w as f32,h as f32));
        let body=egui::Rect::from_min_size(egui::pos2(88.0,38.0),egui::vec2(464.0,138.0));
        let geometry=super::super::Geometry::from_rects(body,capture,(0,0),1.0).unwrap();
        for (index,(name,light)) in [("light",true),("dark",false),("busy-light",true),("busy-dark",false),
            ("solid-black",false),("neutral-gray",false),("solid-blue",false)].into_iter().enumerate(){
            let mut bgra=Vec::with_capacity((w*h*4) as usize);
            for y in 0..h{for x in 0..w{
                let sweep=(x as f32*0.027+y as f32*0.019).sin();
                let rgb=match index{
                    0=>{let v=(235.0+14.0*sweep) as u8;if (x+2*y)%107<3{[117,144,169]}else{[v,v.saturating_add(2),v.saturating_add(6)]}},
                    1=>{let v=(28.0+19.0*sweep) as u8;if (x+2*y)%113<4{[76,102,152]}else{[v,v+7,v+21]}},
                    4=>[0;3], 5=>[122;3], 6=>[24,83,166],
                    _=>{let on=((x/41+y/28)%2==0)^((x+2*y)%97<6);if on{[235,229,213]}else{[30,49,64]}}
                };bgra.extend_from_slice(&[rgb[2],rgb[1],rgb[0],255]);
            }}
            let brightness=if light{0.85}else{0.2};
            let frame=Frame{capture:[0.0,0.0,w as f32,h as f32],body:geometry.body,shape:[60.0,1.0,-1.0,-1.0],env:[0.0,brightness,1.0,1.0],
                motion:[0.0,if light{1.0}else{0.0},0.0,0.0],..Default::default()};
            let plate=CleanPlate{geometry,bgra,brightness,revision:index as u64+1};
            let callback=glass.callback(capture,frame,&plate,Dock::Top).unwrap();
            let pixels=render_pixels(&state,capture,callback);
            if before.is_none() {
                // Make sure the lens shows the actual plate, including uniform and mixed tones.
                let center=&pixels[4*(105*w as usize+320)..][..4];
                assert_eq!(center[3],255,"{name}: center coverage");
                if index==4 {assert!(center[..3].iter().all(|v|*v<35),"{name} {center:?}");}
                if index==5 {assert!(center[..3].iter().all(|v|(65..=160).contains(v)),"{name} {center:?}");}
                if index==6 {assert!(center[2]>center[0]+65 && center[1]>center[0]+20,"{name} {center:?}");}
                if index==2||index==3 {
                    let mut darkest=u8::MAX;let mut brightest=0u8;
                    for y in 75..140{for x in 155..475{let channel=pixels[((y*w+x)*4+1) as usize];darkest=darkest.min(channel);brightest=brightest.max(channel);}}
                    assert!(brightest-darkest>100,"pattern lost on {name}: {darkest}..{brightest}");
                }
            }
            assert_eq!(pixels[3],0,"outside alpha in {name}");
            if let Some(dir)=std::env::var_os("DABAI_GLASS_SHOTS"){
                let mut composed=Vec::with_capacity(pixels.len());
                for (a,b) in pixels.chunks_exact(4).zip(plate.bgra.chunks_exact(4)){
                    let remain=1.0-a[3] as f32/255.0;
                    for (i,j) in [(0,2),(1,1),(2,0)]{composed.push((a[i] as f32+b[j] as f32*remain).min(255.0) as u8);}
                    composed.push(255);
                }
                image::save_buffer(std::path::PathBuf::from(dir).join(format!("{name}.png")),&composed,w,h,image::ColorType::Rgba8).unwrap();
            }
        }
    }

    #[test]
    #[ignore = "需要本机 Direct3D 12，显式运行离屏像素检查"]
    fn dx12_material_pixels_and_shader_error_scope() {
        let state = dx12_state();

        // WGSL 本身合法，实际建立管线时缺失常量值的错误由作用域收集。
        let missing_constant = "
            override required_value : f32;
            fn material(i : MaterialIn) -> vec4<f32> { return vec4<f32>(required_value); }
        ";
        assert!(validate_shader(&format!("{PRELUDE}\n{missing_constant}")).is_ok());
        assert!(Pipeline::new(&state, missing_constant).is_err());
        Pipeline::new(&state, LIQUID_GLASS_SHADER).unwrap();
        let mut pipeline = Pipeline::new(&state, DEBUG_SHADER).unwrap();

        let rect = |x, y, w, h| egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h));
        let capture = rect(0.0, 0.0, SIDE as f32, SIDE as f32);
        let pixels: Vec<u8> = (0..SIDE as u8)
            .flat_map(|y| (0..SIDE as u8).flat_map(move |x| [97, y, x, 255]))
            .collect();

        for (dock, body, [x, y], [outside_x, outside_y]) in [
            (Dock::Top, rect(20.0, 0.0, 24.0, 44.0), [17, 4], [17, 18]),
            (
                Dock::Bottom,
                rect(20.0, 20.0, 24.0, 44.0),
                [17, 59],
                [17, 45],
            ),
            (Dock::Left, rect(0.0, 20.0, 44.0, 24.0), [4, 17], [18, 17]),
            (
                Dock::Right,
                rect(20.0, 20.0, 44.0, 24.0),
                [59, 17],
                [45, 17],
            ),
        ] {
            let geometry = super::super::Geometry::from_rects(body, capture, (0, 0), 1.0).unwrap();
            let plate = CleanPlate {
                geometry,
                bgra: pixels.clone(),
                brightness: 0.0,
                revision: 1,
            };
            let mut frame = Frame {
                capture: [0.0, 0.0, SIDE as f32, SIDE as f32],
                body: geometry.body,
                shape: [7.0, 0.0, 0.0, 0.0],
                notch: [10.0, 12.0, 1.0, 0.0],
                ..Default::default()
            };
            frame.count[0] = 1;
            frame.ctl_rect[0] = [29.0, 18.0, 12.0, 10.0];
            frame.ctl_shape[0][1] = 1.0;
            let shape = pipeline.callback(capture, frame, &plate, dock).unwrap();
            let pixels = render_pixels(&state, capture, shape);
            let pixel = |x, y| {
                let offset = 4 * (y * SIDE as usize + x);
                &pixels[offset..offset + 4]
            };
            assert_eq!(pixel(x, y), &[x as u8, y as u8, 97, 255], "{dock:?}");
            assert_eq!(pixel(outside_x, outside_y), &[0; 4], "{dock:?}");
            if dock == Dock::Top {
                assert!(pixel(29, 22)[1] > 180, "控件边框应清晰可见");
            }
        }
    }

    #[test]
    #[ignore = "需要本机 Direct3D 12，显式运行离屏像素检查"]
    fn dx12_material_exact_outline_and_transparent_edge() {
        let state = dx12_state();
        let mask = "
            fn material(i : MaterialIn) -> vec4<f32> {
                return vec4<f32>(0.0, 0.0, 0.0, select(0.0, 1.0, body_sdf_exact(i.px) < 0.0));
            }
        ";
        let mut exact = Pipeline::new(&state, mask).unwrap();
        let mut glass = Pipeline::new(&state, LIQUID_GLASS_SHADER).unwrap();
        let capture = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::splat(SIDE as f32));

        // 使用同一宿主几何，对比收起、变化途中与展开三种尺寸。
        for (expansion, width, height, radius, flare, flare_h) in [
            (0.0, 26.0, 12.0, 5.0, 5.0, 8.0),
            (0.5, 32.0, 23.0, 8.0, 8.0, 9.0),
            (1.0, 40.0, 32.0, 12.0, 9.0, 14.0),
        ] {
            for dock in [Dock::Top, Dock::Left, Dock::Right, Dock::Bottom] {
                let size = if dock.is_side() {
                    egui::vec2(height, width)
                } else {
                    egui::vec2(width, height)
                };
                let body = egui::Rect::from_center_size(capture.center(), size);
                let geometry =
                    super::super::Geometry::from_rects(body, capture, (0, 0), 1.0).unwrap();
                let plate = CleanPlate {
                    geometry,
                    bgra: [71, 89, 104, 255].repeat((SIDE * SIDE) as usize),
                    brightness: 0.4,
                    revision: 1,
                };
                let frame = Frame {
                    capture: [0.0, 0.0, SIDE as f32, SIDE as f32],
                    body: geometry.body,
                    shape: [radius, expansion, -1.0, -1.0],
                    notch: [flare, flare_h, 1.0, 0.0],
                    env: [0.0, 0.4, 1.0, 1.0],
                    ..Default::default()
                };
                let exact_shape = exact.callback(capture, frame, &plate, dock).unwrap();
                let exact_pixels = render_pixels(&state, capture, exact_shape);
                let glass_shape = glass.callback(capture, frame, &plate, dock).unwrap();
                let glass_pixels = render_pixels(&state, capture, glass_shape);
                let outline = crate::shape::outline_docked(body, dock, flare, flare_h, radius);

                assert_eq!(
                    glass_pixels[4 * (SIDE * (SIDE / 2) + SIDE / 2) as usize + 3],
                    255
                );
                for y in 0..SIDE {
                    for x in 0..SIDE {
                        let point = egui::pos2(x as f32 + 0.5, y as f32 + 0.5);
                        let mut inside = false;
                        let mut distance_sq = f32::INFINITY;
                        let mut previous = *outline.last().unwrap();
                        for &next in &outline {
                            let edge = next - previous;
                            let offset = point - previous;
                            if (next.y > point.y) != (previous.y > point.y)
                                && point.x < previous.x + edge.x * offset.y / edge.y
                            {
                                inside = !inside;
                            }
                            let projection = (offset.dot(edge) / edge.length_sq()).clamp(0.0, 1.0);
                            distance_sq = distance_sq.min((offset - edge * projection).length_sq());
                            previous = next;
                        }
                        let alpha = 4 * (y * SIDE + x) as usize + 3;
                        // 宿主曲线按折线离散，边缘的半个像素留作采样容差。
                        if distance_sq > 0.5 * 0.5 {
                            assert_eq!(
                                exact_pixels[alpha],
                                if inside { 255 } else { 0 },
                                "{dock:?}，展开 {expansion}，像素 ({x}, {y})"
                            );
                        }
                        if !inside && distance_sq > 4.0 {
                            assert_eq!(
                                glass_pixels[alpha], 0,
                                "{dock:?}，展开 {expansion}，轮廓外像素 ({x}, {y})"
                            );
                        }
                    }
                }
            }
        }
    }
}
