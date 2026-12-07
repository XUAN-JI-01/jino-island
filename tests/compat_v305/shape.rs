// V3.0.5 compatibility tests with current sampler fixtures. See LICENSE.
#[cfg(test)]
mod tests {
    use super::*;

    fn inside(points: &[Pos2], p: Pos2) -> bool {
        let mut inside = false;
        let mut prev = *points.last().unwrap();
        for &next in points {
            if (next.y > p.y) != (prev.y > p.y)
                && p.x < (prev.x - next.x) * (p.y - next.y) / (prev.y - next.y) + next.x
            {
                inside = !inside;
            }
            prev = next;
        }
        inside
    }

    #[test]
    fn shoulder_feather_keeps_one_pixel_perpendicular_to_edge() {
        for (width, height, flare, flare_h, radius) in [
            (143.0, 25.0, 5.0, 8.0, 12.5),
            (419.0, 140.0, 17.6, 16.0, 33.0),
        ] {
            let pts = outline(
                Rect::from_min_size(Pos2::ZERO, Vec2::new(width, height)),
                flare,
                flare_h,
                radius,
            );
            for ppp in [1.0, 1.25, 1.5, 2.0] {
                for i in 0..pts.len() - 1 {
                    let d = (pts[i + 1] - pts[i]).normalized();
                    let normal = Vec2::new(d.y, -d.x);
                    for j in [i, i + 1] {
                        let offset = edge_normal(&pts, j) / ppp;
                        assert!(
                            (offset.dot(normal) * ppp - 1.0).abs() < 0.001,
                            "羽化必须沿每段轮廓保持一物理像素：边 {i}，顶点 {j}，缩放 {ppp}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn wings_extend_outside_body_only_at_top() {
        let rect = Rect::from_min_size(Pos2::new(110.0, 0.0), Vec2::new(419.0, 140.0));
        let pts = outline(rect, 17.6, 16.0, 33.0);
        assert!(pts.iter().any(|p| p.x < rect.left() - 17.0));
        assert!(inside(&pts, Pos2::new(rect.left() + 0.2, 70.0)));
        assert!(!inside(&pts, Pos2::new(rect.left() - 0.5, 70.0)));
        // 底部圆角外侧是空的
        assert!(!inside(
            &pts,
            Pos2::new(rect.left() + 2.0, rect.bottom() - 2.0)
        ));
    }
}

#[cfg(test)]
mod dock_tests {
    use super::*;
    #[test]
    fn side_outlines_hug_the_screen_edge_with_the_wings_along_it() {
        let rect = Rect::from_min_size(Pos2::new(0.0, 100.0), Vec2::new(419.0, 140.0));
        let left = outline_docked(rect, Dock::Left, 17.6, 16.0, 33.0);
        let b = Rect::from_points(&left);
        assert!(
            (b.left() - 0.0).abs() < 0.01 && (b.right() - 419.0).abs() < 0.01,
            "{b:?}"
        );
        assert!(
            b.top() < 100.0 - 17.0 && b.bottom() > 240.0 + 17.0,
            "肩部沿屏幕边缘上下展开：{b:?}"
        );
        // 肩部只在贴边处
        assert!(left.iter().filter(|p| p.y < 99.0).all(|p| p.x < 16.5));
        let right_rect = Rect::from_min_size(Pos2::new(81.0, 100.0), Vec2::new(419.0, 140.0));
        let right = outline_docked(right_rect, Dock::Right, 17.6, 16.0, 33.0);
        let b = Rect::from_points(&right);
        assert!(
            (b.right() - 500.0).abs() < 0.01 && (b.left() - 81.0).abs() < 0.01,
            "{b:?}"
        );
        assert!(right
            .iter()
            .filter(|p| p.y < 99.0)
            .all(|p| p.x > 500.0 - 16.5));
        assert_eq!(
            outline_docked(rect, Dock::Top, 5.0, 8.0, 12.0),
            outline(rect, 5.0, 8.0, 12.0)
        );
    }
}

#[cfg(test)]
mod cache_tests {
    use super::*;
    fn frame(ctx: &egui::Context, width: f32, feather: f32) -> std::sync::Arc<egui::Mesh> {
        let out = ctx.run(egui::RawInput::default(), |ctx| {
            fill(
                &ctx.layer_painter(egui::LayerId::background()),
                Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 30.0)),
                5.0,
                8.0,
                12.5,
                Color32::BLACK,
                feather,
            );
        });
        out.shapes
            .into_iter()
            .find_map(|s| {
                if let egui::Shape::Mesh(m) = s.shape {
                    Some(m)
                } else {
                    None
                }
            })
            .unwrap()
    }
    #[test]
    fn unchanged_outline_reuses_geometry_across_frames() {
        let ctx = egui::Context::default();
        let first = frame(&ctx, 300.0, 1.0);
        let second = frame(&ctx, 300.0, 1.0);
        assert!(
            std::sync::Arc::ptr_eq(&first, &second),
            "稳定轮廓不能每帧重新分配网格"
        );
        let changed = frame(&ctx, 320.0, 1.0);
        assert_ne!(first.vertices, changed.vertices);
        let scaled = frame(&ctx, 320.0, 0.5);
        assert_ne!(changed.vertices, scaled.vertices);
    }

    #[test]
    fn animated_outlines_do_not_accumulate_old_meshes() {
        let ctx = egui::Context::default();
        for i in 0..300 {
            let mesh = frame(&ctx, 300.0 + i as f32 / 10.0, 1.0);
            let expected = fill_mesh(
                Rect::from_min_size(Pos2::ZERO, Vec2::new(300.0 + i as f32 / 10.0, 30.0)),
                5.0,
                8.0,
                12.5,
                Color32::BLACK,
                1.0,
            );
            assert_eq!(mesh.vertices, expected.vertices);
            assert_eq!(mesh.indices, expected.indices);
            let count =
                ctx.memory_mut(|m| egui::cache::CacheTrait::len(m.caches.cache::<FillCache>()));
            assert!(count <= 2, "动画不能累积历史轮廓：{count}");
        }
    }
}
