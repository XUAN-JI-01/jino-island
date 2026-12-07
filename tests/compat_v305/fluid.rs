// V3.0.5 compatibility tests with current sampler fixtures. See LICENSE.
#[cfg(test)]
mod tests {
    use super::*;

    fn image_of(color: Color32) -> ColorImage {
        ColorImage {
            size: [8, 8],
            pixels: vec![color; 64],
        }
    }

    fn lum(c: Color32) -> u32 {
        c.r() as u32 + c.g() as u32 + c.b() as u32
    }

    #[test]
    fn collapsed_is_translucent_and_expanded_fades_toward_the_bottom() {
        let (top, bottom) = Fluid::glass_alpha(0.0);
        assert!((top - bottom).abs() < 1e-6, "收起时是一条均匀的半透药丸");
        assert!(top > 0.45 && top < 0.75, "半透但不能糊掉文字：{top}");

        let (top, bottom) = Fluid::glass_alpha(1.0);
        assert!(top > 0.85, "展开后顶部要压得住文字：{top}");
        assert!(bottom < 0.45, "展开后下半段要透出桌面：{bottom}");
        assert!(top > bottom);
    }

    #[test]
    fn base_is_neutral_gray_not_a_neon_wash() {
        let f = Fluid::new();
        let a = f.compose(40.0, 12.0, 163.0, 30.0, 0.0);
        let b = f.compose(120.0, 26.0, 163.0, 30.0, 0.0);
        for c in [a, b] {
            let mx = c.r().max(c.g()).max(c.b()) as i32;
            let mn = c.r().min(c.g()).min(c.b()) as i32;
            assert!(mx - mn <= 8, "底色应接近中性灰，色差只有 {}", mx - mn);
            assert!(c.r() > 18, "微灰不能退化成纯黑");
        }
    }

    #[test]
    fn track_change_fades_color_without_any_brightness_step() {
        let mut f = Fluid::new();
        f.advance(1.0, 0.016);
        f.set_tint([0.9, 0.2, 0.2]);
        f.advance(1.0 + TINT_FADE, 0.016);
        let red = f.compose(60.0, 10.0, 419.0, 140.0, 1.0);

        // 换曲：逐帧看亮度，任何一帧都不许跳（这就是「突兀」的来源）。
        f.set_tint([0.2, 0.8, 0.4]);
        let mut prev = lum(f.compose(60.0, 10.0, 419.0, 140.0, 1.0));
        for i in 0..40 {
            f.advance(f.t + 0.016, 0.016);
            let cur = lum(f.compose(60.0, 10.0, 419.0, 140.0, 1.0));
            let step = (cur as i32 - prev as i32).abs();
            assert!(step <= 8, "第 {i} 帧亮度跳了 {step}，切歌会显得突兀");
            prev = cur;
        }
        let green = f.compose(60.0, 10.0, 419.0, 140.0, 1.0);
        assert!(green.g() > red.g(), "淡入结束应当换成新主色");
    }

    #[test]
    fn color_returns_to_neutral_when_music_stops() {
        let mut f = Fluid::new();
        f.advance(1.0, 0.016);
        f.set_tint([0.95, 0.15, 0.15]);
        f.advance(1.0 + TINT_FADE, 0.016);
        let colored = f.compose(60.0, 70.0, 419.0, 140.0, 1.0);
        f.set_tint(Fluid::neutral());
        f.advance(20.0, 0.016);
        f.advance(20.0 + TINT_FADE + 0.05, 0.016);
        let after = f.compose(60.0, 70.0, 419.0, 140.0, 1.0);
        assert!(
            lum(colored) != lum(after) || colored.r() != after.r(),
            "必须淡回中性"
        );
        // 回到中性后不应再带明显色相
        let mx = after.r().max(after.g()).max(after.b()) as i32;
        let mn = after.r().min(after.g()).min(after.b()) as i32;
        assert!(mx - mn <= 10, "音乐停止后底色应当回到中性灰：{}", mx - mn);
    }

    #[test]
    fn bloom_is_gone_so_animating_stops_after_the_fade() {
        let mut f = Fluid::new();
        f.advance(1.0, 0.016);
        f.set_tint([0.9, 0.3, 0.2]);
        assert!(f.animating(), "淡入期间要刷新");
        f.advance(1.0 + TINT_FADE + 0.1, 0.016);
        assert!(!f.animating(), "淡入结束就该停手");
    }

    #[test]
    fn cursor_glow_fades_in_and_out() {
        let mut f = Fluid::new();
        f.advance(1.0, 0.016);
        f.set_cursor(Some((80.0, 15.0)));
        for _ in 0..40 {
            f.advance(f.t + 0.016, 0.016);
        }
        assert!(
            f.pointer.strength > 0.9,
            "光标在岛上时光晕要亮起来：{}",
            f.pointer.strength
        );
        f.set_cursor(None);
        for _ in 0..60 {
            f.advance(f.t + 0.016, 0.016);
        }
        assert_eq!(f.pointer.strength, 0.0, "移开后光晕必须完全消失");
    }

    #[test]
    fn glow_reaches_middle_and_top_regions() {
        let mut f = Fluid::new();
        f.advance(1.0, 0.016);
        // 面板正中偏上：这正是旧版网格被抹平、完全看不到光的位置。
        let point = (209.5f32, 46.0f32);
        let before = f.compose(point.0, point.1, 419.0, 140.0, 1.0);
        f.set_cursor(Some(point));
        for _ in 0..40 {
            f.advance(f.t + 0.016, 0.016);
        }
        let after = f.compose(point.0, point.1, 419.0, 140.0, 1.0);
        assert!(lum(after) > lum(before) + 15, "中间偏上区域必须有明显光晕");
    }

    #[test]
    fn cursor_glow_is_smooth_across_neighbouring_samples() {
        let mut f = Fluid::new();
        f.advance(1.0, 0.016);
        f.set_cursor(Some((209.5, 70.0)));
        for _ in 0..40 {
            f.advance(f.t + 0.016, 0.016);
        }
        // 沿竖线取样：相邻采样点的亮度不应出现台阶（网格抹平会表现为突变或平段）。
        let mut prev = lum(f.compose(209.5, 2.0, 419.0, 140.0, 1.0));
        for i in 1..28 {
            let y = 2.0 + i as f32 * 5.0;
            let cur = lum(f.compose(209.5, y, 419.0, 140.0, 1.0));
            let step = (cur as i32 - prev as i32).abs();
            assert!(step <= 60, "第 {i} 个采样点亮度跳了 {step}，光晕不连续");
            prev = cur;
        }
    }

    #[test]
    fn chase_light_follows_the_head_and_is_soft() {
        let mut f = Fluid::new();
        f.advance(1.0, 0.016);
        let before = f.compose(120.0, 92.0, 419.0, 140.0, 1.0);
        // 头前 / 头后各取一个基准点（此时还没有追光），后面用来算各自的抬升
        let base_behind = f.compose(260.0, 92.0, 419.0, 140.0, 1.0);
        let base_ahead = f.compose(340.0, 92.0, 419.0, 140.0, 1.0);

        // 播放中：追光常驻，亮度只有拖动时的一半左右。
        f.set_seek(Some((120.0, 92.0)), 0.5);
        for _ in 0..40 {
            f.advance(f.t + 0.016, 0.016);
        }
        let playing = f.compose(120.0, 92.0, 419.0, 140.0, 1.0);
        let spread = f.compose(120.0, 62.0, 419.0, 140.0, 1.0);
        assert!(lum(playing) > lum(before), "进度头要亮于底色");
        assert!(lum(spread) > lum(before), "光要散得开，不能只是一颗硬点");
        // 柔和：单通道抬升不超过 30 级（旧版是 40 级以上的硬白核）
        let lift = (lum(playing) - lum(before)) as f32 / 3.0;
        assert!(lift < 30.0, "追光太亮了：+{lift:.0}/255");

        // 拖动时更亮，但不能亮到突兀
        f.set_seek(Some((120.0, 92.0)), 1.0);
        for _ in 0..40 {
            f.advance(f.t + 0.016, 0.016);
        }
        let dragging = f.compose(120.0, 92.0, 419.0, 140.0, 1.0);
        assert!(lum(dragging) > lum(playing), "拖动应当比播放时更亮");
        let lift = (lum(dragging) - lum(before)) as f32 / 3.0;
        assert!(lift < 55.0, "拖动光也太亮了：+{lift:.0}/255");

        // 追光随位置移动：同一个采样点，头压过来时才亮
        // （底色本身左边偏彩、右边偏灰，跨点比亮度会被底色差淹没，所以固点比）。
        let at300 = f.compose(300.0, 92.0, 419.0, 140.0, 1.0);
        f.set_seek(Some((300.0, 92.0)), 1.0);
        for _ in 0..40 {
            f.advance(f.t + 0.016, 0.016);
        }
        let moved = f.compose(300.0, 92.0, 419.0, 140.0, 1.0);
        assert!(lum(moved) > lum(at300), "追光要跟着走");

        // 并且是**朝后**拖：同样离开头部 40 DIP，头后的抬升要远大于头前。
        let behind = f.compose(260.0, 92.0, 419.0, 140.0, 1.0);
        let ahead = f.compose(340.0, 92.0, 419.0, 140.0, 1.0);
        let lift_behind = lum(behind) as i32 - lum(base_behind) as i32;
        let lift_ahead = lum(ahead) as i32 - lum(base_ahead) as i32;
        assert!(
            lift_behind > lift_ahead + 6,
            "光应当朝后拖：头后 +{lift_behind}，头前 +{lift_ahead}"
        );

        // 没有音源后收干净
        f.set_seek(None, 0.0);
        for _ in 0..80 {
            f.advance(f.t + 0.016, 0.016);
        }
        assert_eq!(f.playhead.strength, 0.0, "没有音源后必须收干净");
        assert!(!f.animating(), "收干净后不应继续刷新");
    }

    #[test]
    fn tint_from_image_ignores_dark_borders() {
        let mut img = image_of(Color32::from_rgb(0, 0, 0));
        for y in 2..6 {
            for x in 2..6 {
                img.pixels[y * 8 + x] = Color32::from_rgb(220, 60, 90);
            }
        }
        let t = Fluid::tint_from_image(&img);
        assert!(t[0] > t[1] && t[0] > t[2], "主色应当偏红：{t:?}");
    }

    #[test]
    fn compose_alpha_stays_within_bounds() {
        let mut f = Fluid::new();
        f.advance(1.0, 0.016);
        f.set_tint([0.9, 0.3, 0.2]);
        f.set_cursor(Some((40.0, 10.0)));
        for _ in 0..30 {
            f.advance(f.t + 0.016, 0.016);
        }
        for expand in [0.0, 0.5, 1.0] {
            for y in [0.0, 14.0, 139.0] {
                let c = f.compose(80.0, y, 419.0, 140.0, expand);
                let (at, ab) = Fluid::glass_alpha(expand);
                let floor = at.min(ab) * 255.0 - 1.0;
                assert!(c.a() as f32 >= floor, "alpha 不能被压到低于底色：{}", c.a());
            }
        }
    }
}
