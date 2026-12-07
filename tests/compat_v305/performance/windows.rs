// V3.0.5 compatibility tests with current sampler fixtures. See LICENSE.
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detailed_sampler_releases_scratch_after_leaving_the_card() {
        let now = Instant::now();
        let mut sampler = Sampler {
            detail: Some(Detail::default()),
            ..Default::default()
        };
        let active = sampler.detail.as_mut().unwrap();
        active.used = Some(now);
        active.icons.insert("example".into(), None);
        sampler.pause_detail(now + Duration::from_secs(5));
        assert_eq!(sampler.detail.as_ref().unwrap().icons.len(), 1);
        sampler.pause_detail(now + Duration::from_secs(16));
        assert!(sampler.detail.is_none());
    }

    #[test]
    fn counter_resets_and_adapter_changes_do_not_spike() {
        assert_eq!(cpu_load([20, 100], [40, 180]), Some(75.));
        assert_eq!(cpu_load([20, 100], [1, 10]), None);
        let prev = HashMap::from([(1, [100, 90]), (2, [800, 900])]);
        let cur = HashMap::from([(1, [300, 40]), (3, [5000, 9000])]);
        assert_eq!(net_rates(&prev, &cur, 2.), [Some(100.), None]);
        let (cores, kernel) = core_loads(&[[0, 0, 0], [0, 0, 0]], &[[50, 80, 20], [100, 100, 0]]);
        assert_eq!(cores, vec![50., 0.]);
        assert_eq!(kernel, Some(15.));
    }
    #[test]
    fn duplicate_adapters_pick_the_one_with_engine_statistics() {
        let card = |dedicated: u64, active: bool, outputs: bool| GpuCandidate {
            dedicated,
            counters: true,
            active,
            outputs,
        };
        let copy = |dedicated: u64| GpuCandidate {
            dedicated,
            counters: false,
            active: true,
            outputs: false,
        };
        // 虚拟显示驱动把同一块 RTX 3050 列成三份，只有第一份有引擎统计（#381）；原来的写法选中最后一份。
        assert_eq!(
            pick_gpu(&[
                card(4096, true, true),
                card(4096, false, false),
                card(4096, false, false)
            ]),
            Some(0)
        );
        assert_eq!(
            pick_gpu(&[
                card(4096, false, false),
                card(4096, false, false),
                card(4096, true, false)
            ]),
            Some(2)
        );
        // 本机实测：副本的 D3DKMT 统计与真身相同，靠计数器实例区分，真身不在第一位也能选中。
        assert_eq!(
            pick_gpu(&[copy(128), copy(128), card(128, true, false)]),
            Some(2)
        );
        // 独显直连：输出在独显上，核显副本都不影响。
        assert_eq!(
            pick_gpu(&[
                card(128, true, false),
                card(4096, true, true),
                card(4096, false, false)
            ]),
            Some(1)
        );
        // 混合显卡：仍显示专用显存大的独显，即使它此刻没有活动、不带输出。
        assert_eq!(
            pick_gpu(&[card(128, true, true), card(4096, false, false)]),
            Some(1)
        );
        // 全部并列时取枚举靠前的。
        assert_eq!(
            pick_gpu(&[card(128, false, false), card(128, false, false)]),
            Some(0)
        );
        assert_eq!(pick_gpu(&[]), None);
    }
    #[test]
    fn engine_counter_luids_use_the_task_manager_instance_format() {
        assert_eq!(
            luid_key(LUID {
                LowPart: 0x10375,
                HighPart: 0
            }),
            "luid_0x00000000_0x00010375"
        );
        // 本机有 GPU 时，计数器列表能读到真实适配器。
        if let Some(luids) = engine_counter_luids() {
            assert!(luids
                .iter()
                .all(|key| key.len() == "luid_0x00000000_0x00000000".len()));
        }
        assert!(logical_processors().is_some_and(|n| n > 0));
    }
    #[test]
    fn detail_sampling_lists_programs_and_volumes() {
        let mut sampler = Sampler::default();
        sampler.read(Instant::now(), true, false);
        std::thread::sleep(Duration::from_millis(1050));
        let r = sampler.read(Instant::now(), true, false);
        assert!(!r.cores.is_empty() && r.cores.iter().all(|v| (0.0..=100.0).contains(v)));
        assert!(
            !r.by_memory.is_empty()
                && r.by_memory
                    .iter()
                    .all(|p| !p.name.is_empty() && p.memory > 0)
        );
        assert!(r.by_memory.windows(2).all(|w| w[0].memory >= w[1].memory));
        assert!(r.volumes.iter().all(|v| v.used <= v.total) && !r.volumes.is_empty());
        assert!(r.memory_cache.is_some() && r.memory_kernel.is_some() && r.memory_free.is_some());
        println!(
            "{:?} {:?} {:?} {:?} {:?}",
            r.cpu_mhz, r.cpu_kernel, r.disk_active, r.link_speed, &r.by_cpu
        );
        let quiet = sampler.read(Instant::now(), false, false);
        assert!(
            quiet.by_memory.is_empty() && quiet.volumes.is_empty(),
            "收起后不再统计程序和分区"
        );
    }
    #[test]
    fn windows_samples_live_cpu_and_memory() {
        let mut sampler = Sampler::default();
        let first = sampler.read(Instant::now(), false, false);
        assert!(first.cpu.is_none());
        std::thread::sleep(Duration::from_millis(1050));
        let next = sampler.read(Instant::now(), false, false);
        assert!(next.cpu.is_some_and(|v| (0.0..=100.0).contains(&v)));
        assert!(next
            .memory
            .is_some_and(|(used, total)| used <= total && total > 0));
        assert_eq!((next.cpu_temp, next.gpu_temp), (None, None));
        println!("{next:?}");
    }
}
