#[cfg(windows)]
static DX12_TEST: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(windows)]
#[test]
fn dx12_small_icons_share_heap_space_and_keep_their_pixels() {
    let _guard = DX12_TEST.lock().unwrap_or_else(|e| e.into_inner());
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::DX12, ..Default::default()
    });
    let Some(adapter) = pollster::block_on(instance.request_adapter(&Default::default())) else { return };
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: wgpu::Limits { max_non_sampler_bindings: 4096, ..Default::default() },
        memory_hints: wgpu::MemoryHints::MemoryUsage, ..Default::default()
    }, None)).unwrap();
    let before = device.generate_allocator_report().unwrap();
    const COUNT: usize = 40;
    let icons: Vec<_> = (0..COUNT).map(|_| device.create_texture(&wgpu::TextureDescriptor {
        label: Some("resident small icon"),
        size: wgpu::Extent3d { width: 16, height: 16, depth_or_array_layers: 1 },
        mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })).collect();
    let report = device.generate_allocator_report().unwrap();
    // Intel Xe uses committed resources because of its driver workaround.
    if report.allocations.len() > before.allocations.len() {
        assert_eq!(report.allocations.len() - before.allocations.len(), COUNT);
        assert!(report.total_allocated_bytes - before.total_allocated_bytes <= COUNT as u64 * 16 * 1024);
        assert!(report.total_reserved_bytes - before.total_reserved_bytes <= 4 * 1024 * 1024);
    }
    let stride = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None, size: (COUNT * stride) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let pixel = wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 };
    let mut encoder = device.create_command_encoder(&Default::default());
    for (index, icon) in icons.iter().enumerate() {
        queue.write_texture(icon.as_image_copy(), &[index as u8, 25, 180, 255], Default::default(), pixel);
        encoder.copy_texture_to_buffer(icon.as_image_copy(), wgpu::TexelCopyBufferInfo {
            buffer: &buffer, layout: wgpu::TexelCopyBufferLayout { offset: (index * stride) as u64, ..Default::default() },
        }, pixel);
    }
    queue.submit([encoder.finish()]);
    let bytes = buffer.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    bytes.map_async(wgpu::MapMode::Read, move |result| tx.send(result).unwrap());
    device.poll(wgpu::Maintain::Wait);
    rx.recv().unwrap().unwrap();
    let mapped = bytes.get_mapped_range();
    for index in 0..COUNT {
        assert_eq!(&mapped[index * stride..][..4], &[index as u8, 25, 180, 255]);
    }
    drop(mapped);
    buffer.unmap();
}

#[cfg(windows)]
#[test]
fn dx12_skipped_frames_release_uploads_and_recover() {
    let _guard = DX12_TEST.lock().unwrap_or_else(|error| error.into_inner());
    egui_wgpu::winit::verify_dx12_surface_recovery();
}

#[cfg(windows)]
#[test]
fn dx12_queue_reuses_completed_upload_buffers() {
    use std::{num::NonZeroU64, sync::mpsc};
    use wgpu::hal::dx12::upload_buffer_stats;

    let _guard = DX12_TEST.lock().unwrap_or_else(|error| error.into_inner());
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::DX12,
        ..Default::default()
    });
    let Some(adapter) =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
    else {
        eprintln!("当前环境没有 DX12 适配器，跳过上传缓冲回归");
        return;
    };
    let info = adapter.get_info();
    assert_eq!(info.backend, wgpu::Backend::Dx12);
    eprintln!("DX12 适配器 {}，驱动 {}", info.name, info.driver);
    let descriptor = wgpu::DeviceDescriptor {
        memory_hints: wgpu::MemoryHints::MemoryUsage,
        ..Default::default()
    };
    let (device, queue) =
        pollster::block_on(adapter.request_device(&descriptor, None)).expect("创建 DX12 设备");

    let buffer = |usage| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("上传缓冲回归"),
            size: 512 * 1024,
            usage,
            mapped_at_creation: false,
        })
    };
    let uploaded = buffer(wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST);
    let readback = buffer(wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ);
    let check_frame = |frame: u8, sizes: &[u64]| {
        let mut offset = 0;
        for (part, &size) in sizes.iter().enumerate() {
            queue
                .write_buffer_with(&uploaded, offset, NonZeroU64::new(size).unwrap())
                .unwrap()
                .fill(frame + part as u8);
            offset += size;
        }

        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(&uploaded, 0, &readback, 0, offset);
        queue.submit([encoder.finish()]);

        let bytes = readback.slice(..offset);
        let (send, receive) = mpsc::channel();
        bytes.map_async(wgpu::MapMode::Read, move |result| {
            send.send(result).unwrap()
        });
        let _ = device.poll(wgpu::Maintain::Wait);
        receive.try_recv().unwrap().unwrap();
        let mapped = bytes.get_mapped_range();
        let mut offset = 0;
        for (part, &size) in sizes.iter().enumerate() {
            let end = offset + size as usize;
            assert!(
                mapped[offset..end]
                    .iter()
                    .all(|&byte| byte == frame + part as u8)
            );
            offset = end;
        }
        drop(mapped);
        readback.unmap();
    };

    let (created, reused) = upload_buffer_stats();
    check_frame(1, &[256, 4096, 256]);
    assert_eq!(upload_buffer_stats(), (created + 3, reused));
    for frame in 2..=24 {
        let sizes = if frame % 2 == 0 {
            [4096, 256, 256]
        } else {
            [256, 4096, 256]
        };
        check_frame(frame, &sizes);
    }
    let (after_created, after_reused) = upload_buffer_stats();
    eprintln!(
        "24 帧内新建 {} 个上传缓冲，复用 {} 次",
        after_created - created,
        after_reused - reused
    );
    assert_eq!(
        (after_created, after_reused),
        (created + 3, reused + 23 * 3)
    );

    // 同一档的逻辑大小可以不同。更大的档位首次使用时会新建缓冲。
    check_frame(25, &[256, 1024, 4096]);
    assert_eq!(upload_buffer_stats(), (created + 3, reused + 24 * 3));
    check_frame(26, &[256, 64 * 1024 + 4, 4096]);
    assert_eq!(upload_buffer_stats(), (created + 4, reused + 24 * 3 + 2));
    check_frame(27, &[8192, 128 * 1024 + 4, 64 * 1024]);
    assert_eq!(upload_buffer_stats(), (created + 5, reused + 24 * 3 + 4));

    // 每档提交比池容量多一个缓冲。下一轮只能复用池容量内的缓冲。
    for (size, retained) in [(1024, 4), (64 * 1024 + 4, 2), (128 * 1024 + 4, 2)] {
        let sizes = vec![size; retained + 1];
        check_frame(28, &sizes);
        let (created, reused) = upload_buffer_stats();
        check_frame(29, &sizes);
        assert_eq!(
            upload_buffer_stats(),
            (created + 1, reused + retained as u64)
        );
    }

    // 大于复用上限的缓冲按原路径新建。
    let large = [256 * 1024 + 4];
    check_frame(30, &large);
    let (created, reused) = upload_buffer_stats();
    check_frame(31, &large);
    assert_eq!(upload_buffer_stats(), (created + 1, reused));
}
