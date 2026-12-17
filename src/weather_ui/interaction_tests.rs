use super::*;
use egui::{Event, Modifiers, PointerButton, Pos2, Rect, Vec2};

/// Exercise the painted widget IDs at their current on-screen positions. A scaled
/// glass card and a top bar change the global origin without moving these targets.
#[test]
fn city_switch_solar_and_attribution_use_the_painted_controls_at_each_scale() {
    let _guard = crate::ui_tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let old = std::env::var_os("DAOZAI_DATA_DIR");
    let area = std::env::temp_dir().join(format!(
        "weather-controls-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_micros()
    ));
    struct Restore(Option<std::ffi::OsString>, std::path::PathBuf);
    impl Drop for Restore {
        fn drop(&mut self) {
            if let Some(value) = &self.0 {
                std::env::set_var("DAOZAI_DATA_DIR", value);
            } else {
                std::env::remove_var("DAOZAI_DATA_DIR");
            }
            let _ = std::fs::remove_dir_all(&self.1);
        }
    }
    let _clean = Restore(old, area.clone());
    std::env::set_var("DAOZAI_DATA_DIR", area);
    for scale in [1., 1.25, 1.5, 2.] {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(scale);
        let app = App::new(
            &ctx,
            crate::app::Options {
                fetch_lyrics: false,
                pet_idle: 1e9,
            },
        );
        let mut panel = Fixture {
            ctx,
            app,
            t: 0.,
            commands: Vec::new(),
        };
        let city = weather::Position {
            label: "杭州".into(),
            region: "浙江".into(),
            lat: 30.2,
            lon: 120.1,
        };
        panel.app.settings.weather_saved = vec![city.clone()];
        panel.app.settings.weather_city.clear();
        panel.app.settings.weather_position = None;
        panel.app.weather.snapshot = Some(weather::Snapshot {
            place: "北京".into(),
            temp: -3.,
            ..Default::default()
        });
        panel.app.show_page(WEATHER_PAGE);
        panel.rest();
        panel.click("weather-place");
        panel.rest();
        assert!(panel.app.weather.picker_open);
        panel.click(("weather-picker-row", 1usize));
        assert_eq!(panel.app.settings.weather_position.as_ref(), Some(&city));
        assert!(!panel.app.weather.picker_open);
        panel.app.weather.snapshot = Some(weather::Snapshot {
            place: "杭州".into(),
            temp: 18.,
            ..Default::default()
        });
        panel.rest();
        panel.app.weather.snapshot.as_mut().unwrap().days = vec![weather::Day::default(); 5];
        panel.rest();
        panel.click("weather-details");
        panel.rest();
        assert!(panel.app.weather_source.forecast_detail);
        panel.app.weather.show_week = true;
        panel.app.weather.loading = true;
        panel.app.weather.snapshot = None;
        panel.rest();
        panel.click("weather-back");
        assert!(!panel.app.weather_source.forecast_detail && !panel.app.weather.show_week);
        panel.rest();
        panel.click("weather-source");
        assert!(panel
            .commands
            .contains(&Cmd::OpenUrl("https://open-meteo.com/".into())));
        assert!(panel.ctx.read_response(egui::Id::new(("card", true, "weather-sun-tile"))).is_none());
    }
}
struct Fixture {
    ctx: egui::Context,
    app: App,
    t: f64,
    commands: Vec<Cmd>,
}
impl Fixture {
    fn frame(&mut self, events: Vec<Event>) {
        self.t += 1. / 60.;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(850., 480.))),
            time: Some(self.t),
            focused: true,
            events,
            ..Default::default()
        };
        let env = Env {
            t: self.t,
            today: "2026-12-03".into(),
            clock: "12:30:00".into(),
            ..Default::default()
        };
        let _ = self.ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    let card =
                        Card::new(ui, egui::pos2(67., 54.), ui.max_rect()).scaled(0., 0., 1.2);
                    self.app
                        .page_weather(&card, &card, &env, &mut self.commands);
                });
        });
    }
    fn rest(&mut self) {
        for _ in 0..24 {
            self.frame(Vec::new());
        }
    }
    fn click(&mut self, name: impl std::hash::Hash) {
        let id = egui::Id::new(("card", true, name));
        let center = self
            .ctx
            .read_response(id)
            .expect("painted weather action")
            .interact_rect
            .center();
        self.frame(vec![Event::PointerMoved(center)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos: center,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
    }
}
