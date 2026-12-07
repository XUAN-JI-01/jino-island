// Existing V3.0.5 compatibility cases. See LICENSE for attribution.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_step_moves_one_pixel_and_the_walk_covers_both_sides() {
        let period = CYCLE;
        let mut previous = offset(Duration::ZERO);
        let (mut lowest, mut highest) = (previous, previous);
        assert_eq!(previous, 0, "启动时先贴边，不改变默认位置");
        for step in 1..=period * 2 {
            let current = offset(STEP * step);
            assert!((current - previous).abs() == 1, "第 {step} 步只应移动 1 个像素：{previous} → {current}");
            (lowest, highest) = (lowest.min(current), highest.max(current));
            previous = current;
        }
        assert_eq!((lowest, highest), (-MAX_SHIFT, MAX_SHIFT), "一个来回应两侧都用满，再回到贴边位置");
        assert_eq!(offset(STEP * period), 0);
    }

    #[test]
    fn shift_follows_the_free_axis_and_respects_the_switch() {
        let elapsed = STEP * MAX_SHIFT as u32; // 走到位移上限
        for dock in [Dock::Top, Dock::Left, Dock::Right] {
            let side = dock.is_side();
            let (x, y) = shift(true, dock, elapsed);
            assert_eq!((x, y), if side {(0, MAX_SHIFT)} else {(MAX_SHIFT, 0)}, "{dock:?}：只能沿不贴边的一轴移动");
            assert_eq!(shift(false, dock, elapsed), (0, 0), "{dock:?}：关闭时必须回到贴边位置");
        }
    }

    #[test]
    fn position_holds_within_a_step_and_starts_over_after_one_cycle() {
        let within = STEP * 2u32 + Duration::from_secs(44);
        assert_eq!(offset(within), offset(STEP * 2u32), "同一步内位置不变，避免窗口抖动");
        let period = STEP * CYCLE;
        for step in [0u32, 1, 5, 11] {
            assert_eq!(offset(STEP * step), offset(period + STEP * step), "一个来回后重复同样的位移");
        }
        assert!(offset(Duration::MAX).abs() <= MAX_SHIFT, "超长运行时间不应溢出");
    }

    #[test]
    fn the_next_step_wakes_up_exactly_on_the_boundary() {
        let step = STEP.as_millis() as u64;
        assert_eq!(until_next_step(Duration::ZERO), STEP, "刚挪完就约下一个间隔，不空转");
        assert_eq!(until_next_step(Duration::from_millis(1)), Duration::from_millis(step - 1));
        assert_eq!(until_next_step(STEP * 2u32 + Duration::from_secs(1)), Duration::from_secs(44));
        assert_eq!(until_next_step(STEP * 2u32), STEP);
        for left in [0u64, 1, 100, 149] {
            let wait = until_next_step(STEP * 3u32 + Duration::from_millis(step - left));
            assert!(wait >= Duration::from_millis(150) && wait <= STEP, "刚过边界时也要留出最小间隔：{left} → {wait:?}");
        }
    }

    #[test]
    fn expanded_dragging_or_editing_holds_the_position() {
        assert!(should_move(false, false, false), "收起静止时应该移动");
        assert!(!should_move(true, false, false), "展开时保持当前位置");
        assert!(!should_move(false, true, false), "拖拽时保持当前位置");
        assert!(!should_move(false, false, true), "编辑时保持当前位置");
        assert!(!should_move(true, true, true));
    }

    #[test]
    fn reopening_walks_back_one_pixel_at_a_time() {
        let target = shift(false, Dock::Top, Duration::ZERO);
        assert_eq!(target, (0, 0));
        // 展开前的位移是 3，直接恢复目标会让整块面板跳 3 像素。
        let mut current = (3, 0);
        let mut frames = 0;
        while current != (0, 0) && frames < 10 {
            current = toward(current, (0, 0));
            frames += 1;
            assert!(frames <= 3, "最多 3 帧就应该收敛");
        }
        assert_eq!(current, (0, 0));
        assert_eq!(toward((0, 0), (0, 0)), (0, 0), "已经到位时不动");
        assert_eq!(toward((3, 0), (-2, 0)), (2, 0), "单轴每次只走 1 个像素");
    }
}
