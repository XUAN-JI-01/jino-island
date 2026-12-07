use crate::{app, egui, Shell};
#[cfg(windows)]
use crate::{diagnostics, DockPlacement, PollClock};
use std::time::Duration;

impl Shell {
    #[cfg(windows)]
    pub(crate) fn fit_canvas(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        if self.native.is_none() || input.viewport_id != egui::ViewportId::ROOT {
            return;
        }
        let size = match self.app.settings.dock.is_side() {
            true => egui::vec2(daozai::side_dock::SIDE_W, daozai::side_dock::SIDE_H),
            false => {
                let requested = self.next_horizontal_width(ctx.pixels_per_point());
                if requested != std::mem::replace(&mut self.horizontal_width, requested) {
                    self.placement_at = PollClock::default();
                }
                egui::vec2(requested + (app::CANVAS_W - app::WIN_W), app::WIN_H)
            }
        };
        input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size));
    }

    #[cfg(windows)]
    pub(crate) fn place_window(&mut self, ctx: &egui::Context) {
        use daozai::display_layout::{connected, selected};
        use daozai::model::Dock;
        let dock = self.app.settings.dock;
        let offset = self.app.placement_offset();
        let drag = self.app.drag_window_offset();
        let avoid = self.app.settings.avoids_top_bar();
        let desired = DockPlacement {
            dock,
            avoid_top_bar: avoid,
            offset: (offset * 10000.).round() as i32,
            drag: ((drag.x * 64.).round() as i32, (drag.y * 64.).round() as i32),
            pixel_shift: self.oled_shift,
        };
        let ppp = ctx.pixels_per_point();
        let new_display = self.placed_display != self.app.settings.display_id;
        let refresh_after =
            if self.native.is_some() && !self.app.displays.is_empty() && dock != Dock::Bottom {
                10
            } else {
                1
            };
        let display_event = self
            .native
            .as_ref()
            .is_some_and(|native| native.take_display_change());
        let refresh = display_event
            || new_display
            || ppp != self.placement_scale
            || self.placement_at.ready(Duration::from_secs(refresh_after));
        if refresh {
            self.app.displays = connected();
            self.placement_at = PollClock::now();
        }
        let display = selected(&self.app.displays, &self.app.settings.display_id);
        let bounds = display.map(|d| d.dock_bounds(dock, avoid));
        if !self.hidden && dock == Dock::Bottom && display.is_some_and(|d| d.auto_bottom != 0) {
            ctx.request_repaint_after(Duration::from_millis(32));
        }
        if self.placed && !refresh && bounds == self.placed_bounds && self.placement == desired {
            return;
        }
        self.placement = desired;
        self.placement_scale = ppp;
        if new_display {
            self.placed_display
                .clone_from(&self.app.settings.display_id);
        }
        let scale = if self.placed && (new_display || self.app.dragging_position()) {
            display
                .map(|d| d.scale(self.app.settings.island_scale() * ctx.zoom_factor()))
                .unwrap_or(ppp)
        } else {
            ppp
        };
        let positioned = bounds.zip(self.native.as_mut()).is_some_and(|(area, w)| {
            w.place_on_display(
                scale,
                area,
                offset,
                dock,
                self.oled_shift,
                drag,
                self.horizontal_width,
            )
        });
        let show = if positioned {
            self.placed_bounds = bounds;
            let was_hidden = !std::mem::replace(&mut self.placed, true);
            if was_hidden {
                diagnostics::startup("目标屏幕物理坐标定位完成，已请求显示");
            }
            was_hidden
        } else {
            self.t0.elapsed() >= Duration::from_secs(2)
        };
        if show {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        }
    }
    #[cfg(not(windows))]
    pub(crate) fn place_window(&mut self, ctx: &egui::Context) {
        if self.placed {
            return;
        }
        if let Some(screen) = ctx.input(|i| i.viewport().monitor_size) {
            self.win_x = ((screen.x - app::WIN_W) * 0.5).round();
            let position = egui::pos2(self.win_x, 0.);
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(position));
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            self.placed = true;
        }
    }
}
