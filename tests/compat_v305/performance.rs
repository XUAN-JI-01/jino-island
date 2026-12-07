// V3.0.5 compatibility tests with current sampler fixtures. See LICENSE.
#[cfg(all(windows, test))]
mod tests {
    use super::*;
    use ::windows::Win32::{
        Foundation::FILETIME,
        System::Threading::{GetCurrentProcess, GetProcessTimes},
    };

    fn cpu_seconds() -> f64 {
        let (mut created, mut ended, mut kernel, mut user) = Default::default();
        unsafe {
            GetProcessTimes(
                GetCurrentProcess(),
                &mut created,
                &mut ended,
                &mut kernel,
                &mut user,
            )
        }
        .unwrap();
        let ticks = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
        (ticks(kernel) + ticks(user)) as f64 / 1e7
    }

    #[test]
    fn chart_history_does_not_retain_process_icons_or_names() {
        let icon = std::sync::Arc::new(egui::ColorImage::new([32, 32], egui::Color32::WHITE));
        let latest = Reading {
            cpu: Some(15.),
            cpu_temp: Some(62.),
            gpu: Some(6.),
            gpu_temp: Some(54.),
            memory: Some((5, 10)),
            network: [Some(40.), None],
            disk: [None, Some(25.)],
            cores: vec![10., 20.],
            gpu_name: "Test GPU".into(),
            by_memory: vec![Process {
                name: "example".into(),
                icon: Some(icon.clone()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let history: Vec<_> = (0..60).map(|_| latest.chart_sample()).collect();
        assert_eq!(std::sync::Arc::strong_count(&icon), 2);
        for sample in history {
            assert!(sample.by_memory.is_empty() && sample.gpu_name.is_empty());
            assert_eq!(
                (sample.cpu, sample.cpu_temp, sample.gpu, sample.gpu_temp),
                (latest.cpu, latest.cpu_temp, latest.gpu, latest.gpu_temp)
            );
            assert_eq!(
                (
                    sample.ram(),
                    sample.network,
                    sample.disk,
                    sample.cores.as_slice()
                ),
                (
                    Some(50.),
                    latest.network,
                    latest.disk,
                    latest.cores.as_slice()
                )
            );
        }
    }

    #[test]
    fn collapsed_readings_keep_the_last_program_lists() {
        let program = |name: &str| Process {
            name: name.into(),
            cpu: 1.,
            memory: 1,
            ..Default::default()
        };
        let open = Reading {
            by_cpu: vec![program("a")],
            by_memory: vec![program("b")],
            memory_cache: Some(5),
            ..Default::default()
        };
        let mut collapsed = Reading::default();
        collapsed.keep_lists(open.clone());
        assert_eq!(
            (
                collapsed.by_cpu.clone(),
                collapsed.by_memory.clone(),
                collapsed.memory_cache
            ),
            (open.by_cpu.clone(), open.by_memory.clone(), Some(5))
        );
        let mut warming = Reading {
            by_memory: vec![program("c")],
            ..Default::default()
        };
        warming.keep_lists(open.clone());
        assert_eq!(
            (warming.by_memory[0].name.as_str(), warming.by_cpu.clone()),
            ("c", open.by_cpu.clone())
        );
        let mut fresh = Reading {
            by_memory: vec![program("c")],
            by_cpu: vec![program("d")],
            ..Default::default()
        };
        fresh.keep_lists(open);
        assert_eq!(fresh.by_cpu[0].name, "d");
    }

    #[test]
    fn performance_temperature_switch_clears_cached_and_pending_values() {
        use std::sync::{atomic::Ordering, mpsc, Arc};
        let (stop, _stopped) = mpsc::channel();
        let shared = Arc::new(Shared::default());
        let mut monitor = Monitor {
            worker: Some(Worker {
                stop,
                shared: shared.clone(),
            }),
            ..Default::default()
        };
        let ctx = egui::Context::default();
        let reading = Reading {
            cpu: Some(40.),
            cpu_temp: Some(55.),
            gpu_temp: Some(65.),
            ..Default::default()
        };
        monitor.tick(true, false, false, true, &ctx);
        let at = Instant::now();
        shared.data.lock().unwrap().publish(at, reading.clone());
        monitor.tick(true, false, false, true, &ctx);
        assert!(shared.mode.load(Ordering::Relaxed) & Worker::TEMPERATURE != 0);
        assert_eq!(
            (monitor.latest.cpu_temp, monitor.latest.gpu_temp),
            (Some(55.), Some(65.))
        );

        monitor.tick(true, false, false, false, &ctx);
        assert!(shared.mode.load(Ordering::Relaxed) & Worker::TEMPERATURE == 0);
        assert_eq!(
            (
                monitor.latest.cpu,
                monitor.latest.cpu_temp,
                monitor.latest.gpu_temp
            ),
            (Some(40.), None, None)
        );
        assert!(monitor
            .history
            .iter()
            .all(|(_, r)| r.cpu == Some(40.) && r.cpu_temp.is_none() && r.gpu_temp.is_none()));

        // 此份采样在关闭前启动，直到重新开启时才提交结果。
        shared.data.lock().unwrap().publish(at, reading.clone());
        monitor.tick(true, false, false, true, &ctx);
        assert_eq!(
            (
                monitor.latest.cpu,
                monitor.latest.cpu_temp,
                monitor.latest.gpu_temp
            ),
            (Some(40.), None, None)
        );
        shared.data.lock().unwrap().publish(Instant::now(), reading);
        monitor.tick(true, false, false, true, &ctx);
        assert_eq!(
            (monitor.latest.cpu_temp, monitor.latest.gpu_temp),
            (Some(55.), Some(65.))
        );
    }

    #[test]
    #[ignore = "单独运行以测量实际系统采样的 CPU 时间"]
    fn continuous_sampling_cost() {
        let ctx = egui::Context::default();
        let mut monitor = Monitor::default();
        monitor.tick(true, false, false, true, &ctx);
        std::thread::sleep(Duration::from_secs(3));
        monitor.tick(true, false, false, true, &ctx);
        let wall = Instant::now();
        let cpu = cpu_seconds();
        std::thread::sleep(Duration::from_secs(45));
        monitor.tick(true, true, true, true, &ctx);
        let elapsed = wall.elapsed().as_secs_f64();
        let used = cpu_seconds() - cpu;
        let count = monitor.history.iter().filter(|(t, _)| *t >= wall).count();
        println!(
            "elapsed={elapsed:.3} cpu_seconds={used:.4} one_core_pct={:.3} samples={count}",
            100. * used / elapsed
        );
        assert!((43..=46).contains(&count));
        assert!(monitor.latest.cpu.is_some() && monitor.latest.memory.is_some());
    }
}
