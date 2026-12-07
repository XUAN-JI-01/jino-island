use super::*;

const SHEETS: [&[u8]; 3] = [
    include_bytes!("../../assets/weather/qweather-01-project.png"),
    include_bytes!("../../assets/weather/qweather-02-api-key.png"),
    include_bytes!("../../assets/weather/qweather-03-daozai.png"),
];

impl State {
    fn prepare_guide(&mut self, ctx: &egui::Context) {
        if !self.tutorial_textures.is_empty() {
            return;
        }
        for (sheet, bytes) in SHEETS.iter().enumerate() {
            if sheet == 2 {
                self.tutorial_step10 = self.tutorial_textures.len();
            }
            let Ok(decoded) = image::load_from_memory(bytes) else {
                continue;
            };
            let pixels = decoded.into_rgba8();
            let width = pixels.width() as usize;
            let height = if sheet == 1 {
                pixels.height().min(1880)
            } else {
                pixels.height()
            } as usize;
            let stride = width * 4;
            for (index, tile) in pixels.as_raw()[..height * stride]
                .chunks(stride * 1024)
                .enumerate()
            {
                let image =
                    egui::ColorImage::from_rgba_unmultiplied([width, tile.len() / stride], tile);
                self.tutorial_textures.push(ctx.load_texture(
                    format!("weather-tutorial-{sheet}-{}", index * 1024),
                    image,
                    egui::TextureOptions::LINEAR,
                ));
            }
        }
    }
    fn guide(&mut self, ui: &mut egui::Ui) {
        let fit = crate::tr!("适应宽度", "Fit width");
        ui.horizontal_wrapped(|ui| {
            ui.strong(crate::tr!(
                "配置教程 · 步骤 01–10",
                "Setup guide · Steps 01–10"
            ));
            let selected = if self.tutorial_zoom > 0. {
                format!("{:.0}%", 100. * self.tutorial_zoom)
            } else {
                fit.to_owned()
            };
            egui::ComboBox::from_id_salt("weather-tutorial-zoom")
                .width(100.)
                .selected_text(selected)
                .show_ui(ui, |ui| {
                    for (scale, label) in [(0., fit), (1., "100%"), (1.5, "150%"), (2., "200%")] {
                        ui.selectable_value(&mut self.tutorial_zoom, scale, label);
                    }
                });
        });
        ui.add_space(8.);
        settings_hint(ui,crate::tr!("仅需 GeoAPI + 天气预报两类权限，已涵盖搜索、实况、七日预报和日出日落。无需控制台 API。","GeoAPI and Weather Forecast permissions cover search, current conditions, seven-day forecasts, and sunrise and sunset times."));
        settings_hint(
            ui,
            crate::tr!(
                "教程可离线连续滚动查看，支持适应宽度与放大。",
                "Scroll through the offline guide. Choose Fit width or zoom in."
            ),
        );
        ui.add_space(8.);
        self.prepare_guide(ui.ctx());
        let width = if self.tutorial_zoom > 0. {
            1040. * self.tutorial_zoom
        } else {
            (ui.available_width() - 12.).max(1.)
        };
        egui::ScrollArea::both().id_salt("weather-tutorial").auto_shrink([false;2]).show(ui,|ui|{
            ui.spacing_mut().item_spacing.y=0.;
            for (index,texture) in self.tutorial_textures.iter().enumerate(){
                if index==self.tutorial_step10{
                    ui.add_space(14.);
                    ui.heading(crate::tr!("10  回Jino的小岛配置并启用","10  Finish setup in Jino的小岛"));
                    ui.add_space(8.);
                    ui.label(crate::tr!("填写 API Host 和 API Key，点「测试连接」。通过后搜索并选择城市，点「保存并启用」。","Enter the API host and key and click Test connection. When it passes, find and choose a city, then click Save and enable."));
                    ui.label(crate::tr!("当前生效变为「和风天气」后，切换完成。配置可收起；城市选择与应用按钮保持可用。","Setup is complete when QWeather is the active source. Collapse setup to keep the city controls in view."));
                    ui.add_space(10.);
                }
                let size=texture.size_vec2();
                ui.add(egui::Image::new(texture).fit_to_exact_size(size*(width/size.x)));
            }
        });
    }
}
impl App {
    pub(crate) fn weather_tutorial_ui(&mut self, ctx: &egui::Context) {
        let guide = &mut self.weather_source;
        if !guide.tutorial_open {
            guide.tutorial_textures.clear();
            return;
        }
        let builder = egui::ViewportBuilder::default()
            .with_icon(crate::theme::app_icon())
            .with_title(crate::tr!(
                "和风天气配置教程 · Jino的小岛",
                "QWeather setup guide · Jino的小岛"
            ))
            .with_min_inner_size([520., 420.])
            .with_inner_size([820., 680.]);
        let dark = self
            .settings
            .settings_theme
            .dark(crate::settings_theme::system_dark(ctx));
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("daozai-weather-tutorial"),
            builder,
            |ctx, _| {
                if ctx.input(|i| i.viewport().close_requested()) {
                    guide.tutorial_open = false;
                    guide.tutorial_textures.clear();
                    return;
                }
                let previous = ctx.style();
                let visuals = if dark {
                    egui::Visuals::dark()
                } else {
                    egui::Visuals::light()
                };
                let frame = egui::Frame::new().fill(visuals.panel_fill).inner_margin(16);
                ctx.set_visuals(visuals);
                egui::CentralPanel::default()
                    .frame(frame)
                    .show(ctx, |ui| guide.guide(ui));
                ctx.set_style(previous);
            },
        );
    }
}
