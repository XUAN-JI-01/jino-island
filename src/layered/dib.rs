use std::{mem::size_of, ptr::NonNull};
use windows::{
    core::{Error, Result},
    Win32::{
        Foundation::{COLORREF, HWND, POINT, SIZE},
        Graphics::Gdi::*,
        UI::WindowsAndMessaging::*,
    },
};

/// Converts readback bytes directly into the DIB selected by Windows. When the
/// source supplied no alpha, the outline is applied before comparing the pixel.
fn copy_into_dib(target: &mut [u8], rgba: &[u8], mask: Option<&[u8]>, compare: bool) -> bool {
    debug_assert_eq!(target.len(), rgba.len());
    let output = target.chunks_exact_mut(4);
    let input = rgba.chunks_exact(4);
    let Some(alpha) = mask else {
        for (dst, src) in output.zip(input) {
            dst.copy_from_slice(&[src[2], src[1], src[0], src[3]]);
        }
        return true;
    };
    debug_assert_eq!(alpha.len(), rgba.len() / 4);
    let mut dirty = !compare;
    for ((dst, src), &a) in output.zip(input).zip(alpha) {
        let pixel = [src[2].min(a), src[1].min(a), src[0].min(a), a];
        if !compare || dst != pixel {
            dst.copy_from_slice(&pixel);
            dirty = true;
        }
    }
    dirty
}

pub(super) struct Dib {
    dc: HDC,
    selected: HBITMAP,
    previous: HGDIOBJ,
    data: NonNull<u8>,
    size: [i32; 2],
}
impl Dib {
    pub(super) fn allocate(size: [i32; 2]) -> Result<Self> {
        let [w, h] = size;
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as _,
            biPlanes: 1,
            biBitCount: 32,
            biWidth: w,
            biHeight: -h,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return Err(Error::from_win32());
            }
            let mut ptr = std::ptr::null_mut();
            let bitmap = CreateDIBSection(
                dc,
                &BITMAPINFO {
                    bmiHeader: header,
                    ..Default::default()
                },
                DIB_RGB_COLORS,
                &mut ptr,
                None,
                0,
            );
            let selected = match bitmap {
                Ok(v) => v,
                Err(e) => {
                    let _ = DeleteDC(dc);
                    return Err(e);
                }
            };
            let Some(data) = NonNull::new(ptr.cast::<u8>()) else {
                let err = Error::from_win32();
                let _ = DeleteObject(selected);
                let _ = DeleteDC(dc);
                return Err(err);
            };
            let previous = SelectObject(dc, selected);
            if previous.is_invalid() {
                let err = Error::from_win32();
                let _ = DeleteObject(selected);
                let _ = DeleteDC(dc);
                return Err(err);
            }
            Ok(Self {
                dc,
                selected,
                previous,
                data,
                size,
            })
        }
    }
    pub(super) fn fits(&self, size: [i32; 2]) -> bool {
        self.size == size
    }
    #[cfg(test)]
    pub(super) fn test_bytes(&self) -> &[u8] {
        let count = self.size[0] as usize * self.size[1] as usize * 4;
        unsafe { std::slice::from_raw_parts(self.data.as_ptr(), count) }
    }
    pub(super) fn upload(
        &mut self,
        window: HWND,
        position: POINT,
        rgba: &[u8],
        mask: Option<&[u8]>,
        compare: bool,
    ) -> Result<bool> {
        let source = POINT::default();
        let native_size = SIZE {
            cx: self.size[0],
            cy: self.size[1],
        };
        let alpha = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
            BlendFlags: 0,
        };
        unsafe {
            let target = std::slice::from_raw_parts_mut(self.data.as_ptr(), rgba.len());
            if !copy_into_dib(target, rgba, mask, compare) {
                return Ok(false);
            }
            let _ = GdiFlush();
            UpdateLayeredWindow(
                window,
                None,
                Some(&position),
                Some(&native_size),
                self.dc,
                Some(&source),
                COLORREF(0),
                Some(&alpha),
                ULW_ALPHA,
            )?;
            Ok(true)
        }
    }
}
impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            let _ = DeleteObject(self.selected);
            let _ = DeleteDC(self.dc);
        }
    }
}
#[cfg(test)]
mod frame_memory_tests {
    use super::copy_into_dib;

    #[test]
    fn masked_frame_writes_the_native_pixels_without_a_full_rgba_copy() {
        for [width, height] in [[960, 402], [1440, 603]] {
            let pixels = width * height;
            let mut input: Vec<u8> = (0..pixels * 4)
                .map(|i| ((i * 137 + 41) % 256) as u8)
                .collect();
            let mask: Vec<u8> = (0..pixels).map(|i| (i % 256) as u8).collect();
            let mut legacy = Vec::new();
            crate::layered::apply_mask(&input, &mask, &mut legacy);
            let capacity = legacy.capacity();
            let mut target = vec![0x3e; pixels * 4];
            assert!(copy_into_dib(&mut target, &input, Some(&mask), false));
            for (dst, original) in target.chunks_exact(4).zip(legacy.chunks_exact(4)) {
                assert_eq!(dst, [original[2], original[1], original[0], original[3]]);
            }
            assert!(!copy_into_dib(&mut target, &input, Some(&mask), true));
            // A changed source pixel outside the island is still a visually identical frame.
            input[0] ^= 255;
            assert!(!copy_into_dib(&mut target, &input, Some(&mask), true));
            input[255 * 4] ^= 255;
            assert!(copy_into_dib(&mut target, &input, Some(&mask), true));
            assert_eq!(capacity, pixels * 4);
            eprintln!(
                "{}x{}: {} bytes of persistent RGBA scratch eliminated",
                width, height, capacity
            );
        }
    }

    #[test]
    #[ignore = "requires the Windows D3D12 software adapter"]
    fn software_capture_retires_only_finished_large_buffers_and_recreates_the_frame() {
        use eframe::{
            egui,
            egui_wgpu::capture::{capture_channel, CaptureState},
            wgpu,
        };
        use std::time::{Duration, Instant};
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::DX12,
            ..Default::default()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            force_fallback_adapter: true,
            ..Default::default()
        }))
        .expect("D3D12 software adapter");
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default(), None))
                .unwrap();
        let [width, height] = [960u32, 402u32];
        let size = u64::from(width) * u64::from(height) * 4;
        let descriptor = wgpu::TextureDescriptor {
            label: Some("simulated presentation surface"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        };
        let presentation = device.create_texture(&descriptor);
        let mut slot = None;
        for color in [[9u8, 41, 73, 255], [177, 2, 81, 255]] {
            let state = slot.insert(CaptureState::new(&device, &presentation));
            let bytes = color.repeat((width * height) as usize);
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("simulated completed screenshot"),
                size,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            queue.write_buffer(&buffer, 0, &bytes);
            queue.submit([]);
            let (sender, receiver) = capture_channel();
            state.read_screen_rgba(
                egui::Context::default(),
                buffer,
                vec![],
                sender,
                egui::ViewportId::ROOT,
            );
            assert!(
                !CaptureState::release_after_idle(
                    &mut slot,
                    Instant::now() + Duration::from_secs(60)
                ),
                "an outstanding map must be delivered"
            );
            let _ = device.poll(wgpu::Maintain::Wait);
            let (_, _, frame) = receiver.recv_timeout(Duration::from_secs(3)).unwrap();
            assert_eq!(frame.size, [width as usize, height as usize]);
            assert!(frame.pixels.iter().all(|pixel| pixel.to_array() == color));
            assert!(!CaptureState::release_after_idle(
                &mut slot,
                Instant::now() + Duration::from_secs(10)
            ));
            let before = device.generate_allocator_report();
            assert!(CaptureState::release_after_idle(
                &mut slot,
                Instant::now() + Duration::from_secs(60)
            ));
            assert!(slot.is_none());
            let _ = device.poll(wgpu::Maintain::Wait);
            if let (Some(before), Some(after)) = (before, device.generate_allocator_report()) {
                eprintln!(
                    "DX12 allocated bytes {} -> {}, reserved {} -> {}",
                    before.total_allocated_bytes,
                    after.total_allocated_bytes,
                    before.total_reserved_bytes,
                    after.total_reserved_bytes
                );
                assert!(after.total_allocated_bytes <= before.total_allocated_bytes);
            }
        }
        let tiny = device.create_texture(&wgpu::TextureDescriptor {
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            ..descriptor
        });
        slot = Some(CaptureState::new(&device, &tiny));
        assert!(!CaptureState::release_after_idle(
            &mut slot,
            Instant::now() + Duration::from_secs(60)
        ));
        eprintln!("D3D12 {}: {} bytes of RGBA capture texture plus {} bytes of completed staging released",adapter.get_info().name,size,size);
    }
}
