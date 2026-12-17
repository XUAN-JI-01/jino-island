use super::*;
const CONSOLE: &str = "https://console.qweather.com/";
const PRICE: &str = "https://dev.qweather.com/docs/finance/pricing/";
const KEY_LIMIT: &str = "https://blog.qweather.com/announce/request-volume-limit-for-api-key/";

pub(super) fn policy(ui: &mut egui::Ui) {
    settings_hint(ui,crate::tr!("天气和基础服务每月免费额度 50,000 次，同一账号共享。超额可能产生费用，以控制台为准。","Weather and basic services share 50,000 free requests per account each month. Overage charges may apply."));
    settings_hint(ui,crate::tr!("和风计划自 2027 年 2 月 1 日起逐步限制 API Key 认证，每天最多 1,000 次。","Starting 1 Feb 2027, QWeather plans to phase in a daily cap of 1,000 requests for API key authentication."));
    ui.hyperlink_to(
        crate::tr!("查看 API Key 限制公告", "API key announcement"),
        KEY_LIMIT,
    );
}

struct Guide<'a> {
    ui: &'a mut egui::Ui,
    z: f32,
    accent: Color32,
}
impl Guide<'_> {
    fn block(&mut self, title: &str, text: &str) {
        self.ui.add_space(10.);
        self.ui
            .label(RichText::new(title).size(16. * self.z).strong());
        self.ui
            .add(egui::Label::new(RichText::new(text).size(14. * self.z)).wrap());
    }
    fn map(&mut self, parts: &[(&str, &str)]) {
        let ink = self.accent;
        let z = self.z;
        egui::Frame::new()
            .fill(ink.gamma_multiply(0.085))
            .corner_radius(12)
            .inner_margin(16)
            .show(self.ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 8.;
                for (i, (name, value)) in parts.iter().enumerate() {
                    if i > 0 {
                        ui.separator();
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.add_sized(
                            [124. * z, 22. * z],
                            egui::Label::new(
                                RichText::new(*name).color(ink).size(14. * z).strong(),
                            )
                            .wrap(),
                        );
                        ui.add(egui::Label::new(RichText::new(*value).size(14. * z)).wrap());
                    });
                }
            });
    }
}

impl State {
    fn guide(&mut self, ui: &mut egui::Ui) {
        let ink = if ui.visuals().dark_mode {
            Color32::from_rgb(110, 205, 255)
        } else {
            Color32::from_rgb(0, 90, 153)
        };
        let pages = [
            crate::tr!("01  注册与项目", "01  Mode"),
            crate::tr!("02  创建凭据", "02  Credentials"),
            crate::tr!("03  接入小岛", "03  Connect"),
            crate::tr!("04  查用量", "04  Usage"),
        ];
        let mut z = self.tutorial_zoom.max(1.).min(1.5);
        ui.spacing_mut().item_spacing.y = 7.;
        ui.visuals_mut().override_text_color = Some(if ui.visuals().dark_mode {
            Color32::from_gray(213)
        } else {
            Color32::from_gray(50)
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(crate::tr!("和风天气配置指南", "QWeather setup"))
                    .size(21.)
                    .strong(),
            );
            ui.add_space(12.);
            ui.hyperlink_to(crate::tr!("打开和风控制台", "Open console"), CONSOLE);
            ui.add_space(8.);
            for (value, name) in [(1., "100%"), (1.25, "125%"), (1.5, "150%")] {
                ui.selectable_value(&mut z, value, name);
            }
        });
        self.tutorial_zoom = z;
        ui.horizontal_wrapped(|ui| {
            for (i, label) in pages.iter().enumerate() {
                if ui
                    .selectable_value(&mut self.tutorial_page, i, RichText::new(*label).size(14.))
                    .clicked()
                {
                    self.guide_jump=Some(i);
                }
            }
        });
        ui.separator();
        let jump=self.guide_jump.take();
        egui::ScrollArea::vertical().id_salt("weather-continuous").auto_shrink([false;2]).show(ui,|ui|{
            let width=(ui.available_width()-12.).clamp(240.,1000.*z);
            let top=ui.clip_rect().top();
            let mut active=0;
            ui.horizontal_top(|ui|{
                ui.add_space(((ui.available_width()-width)*0.5-8.).max(0.));
                ui.vertical(|ui|{
                    ui.set_width(width);
                    for (i,title) in pages.iter().enumerate(){
                        let anchor=ui.label(RichText::new(*title).strong().color(ink).size(18.*z));
                        if jump==Some(i){anchor.scroll_to_me(Some(egui::Align::TOP));}
                        if anchor.rect.top()<=top+24.{active=i;}
                        if i==0 {
                            let mut g=Guide{ui,z,accent:ink};
                    g.map(&[("Open-Meteo",crate::tr!("实况、逐小时和七日预报。无需 Key。","Conditions and hourly and daily forecasts. No key needed.")),
                        (crate::tr!("组合模式","Combined"),crate::tr!("Open-Meteo 查天气，和风查城市和预警。","Open-Meteo for weather, QWeather for cities and alerts.")),
                        (crate::tr!("和风独立","QWeather only"),crate::tr!("和风提供城市、实况、七日预报和可选预警。","QWeather for cities, conditions, daily forecasts and optional alerts."))]);
                    g.block(crate::tr!("只想增加天气预警？","Adding alerts?"),crate::tr!("打开「设置 → 天气 → 和风天气」，选择「组合模式」。小岛会用同一城市的坐标查询两个服务。原有 Open-Meteo 城市列表会保留。","Open Settings → Weather → QWeather and select Combined. Both services use the selected coordinates. Your Open-Meteo city list is preserved."));

                        }
                        let first=[0,5,9,10][i];
                        let end=[5,9,10,10][i];
                        for step in first..end{
                            self.picture(ui,step,z,ink);
                            if step==6{
                                ui.hyperlink_to("查看和风官方凭据说明","https://dev.qweather.com/docs/configuration/project-and-key/");
                            }
                            if step==8{ui.hyperlink_to("查找 API Host","https://dev.qweather.com/docs/configuration/api-host/");}
                        }
                        if i==2{
                            let mut g=Guide{ui,z,accent:ink};
                            g.block(crate::tr!("核对测试结果","Check the test result"),crate::tr!("小岛用北京做连接测试。组合模式检查城市与预警，和风独立检查城市、实况和七日预报。测试通过后请手动选择自己的城市，核对省市再保存。","The test uses Beijing. Combined checks cities and alerts. QWeather only checks cities, conditions and a daily forecast. Choose your own city and verify the region before saving."));
                    g.block(crate::tr!("确认配置生效","Verify the setup"),crate::tr!("组合模式下「当前生效」显示 Open-Meteo + QWeather。已保存多个城市时，点击城市行即可切换。只更新当前城市。","In Combined mode look for Open-Meteo + QWeather as the active source. Select a saved city to switch. Only the active city updates."));
                    g.block(crate::tr!("没有弹窗也可能正常","No alert yet?"),crate::tr!("开启后约每 15 分钟查询一次，首次查询没有生效中的预警时不会弹窗。预警可能延迟，请以当地气象部门发布为准。","Checks run about every 15 minutes. No active alert means no popup. Alerts may be delayed. Follow your local weather authority."));
                            g.block("开启天气预警播报","确认「消息提醒」总开关已打开，在天气设置中开启「天气预警播报」。");
                        }
                        if i==3{
                            let mut g=Guide{ui,z,accent:ink};
                    g.map(&[(crate::tr!("本机保护","Device limits"),crate::tr!("每日 1,000 次，每月 5,000 次。达到任一上限即暂停和风请求。","1,000 per day and 5,000 per month. Either limit pauses QWeather requests.")),
                    (crate::tr!("预警开启","Alerts on"),crate::tr!("连续运行 24 小时，组合模式约 96 次，和风独立约 124 次。","About 96 Combined or 124 QWeather-only requests per 24 hours."))]);
                    g.block(crate::tr!("怎样读懂用量","Read the counters"),crate::tr!("以上按单城正常自动更新估算。测试、搜索、手动刷新和失败尝试另计。本机按当地日期计数，其他设备的用量请去控制台查看。","Estimates assume one city and normal automatic updates. Tests, searches, refreshes and failed attempts count separately. Local dates apply. See the console for account-wide usage."));
                    policy(g.ui);
                    g.ui.hyperlink_to(crate::tr!("查看官方阶梯定价","Pricing"),PRICE);
                    g.block(crate::tr!("连接失败或收到 403、429","Connection failed, 403 or 429"),crate::tr!("先检查 Host、Key 和项目权限，再查控制台用量与余额。遇到限流先暂停，恢复后再测试一次。预警报错可在天气页点「重新检查预警」。","Check the host, key and permissions, then usage and balance. Wait for limits to reset before retesting. For alert errors use Retry in Weather."));
                            ui.horizontal_wrapped(|ui|{
                                if ui.button("返回顶部").clicked(){ self.guide_jump=Some(0); ui.ctx().request_repaint(); }
                                if ui.button(crate::tr!("回到天气设置","Return to Weather")).clicked(){self.tutorial_open=false;}
                            });
                        }
                        ui.add_space(16.);
                    }
                });
            });
            self.tutorial_page=jump.unwrap_or(active);
        });
    }
}
impl App {
    pub(crate) fn weather_tutorial_ui(&mut self, ctx: &egui::Context) {
        let guide = &mut self.weather_source;
        if !guide.tutorial_open {
            guide.guide_images=Default::default();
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
                    guide.guide_images=Default::default();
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
                    .show(ctx, |ui| {crate::extras::settings_apply_style(ui); guide.guide(ui)});
                ctx.set_style(previous);
            },
        );
    }
}

// These are the supplied walkthrough screenshots. Credentials and contact
// details are masked in the source illustrations and never come from settings.
const PICTURES: [(&[u8], &str, &str); 10] = [
(include_bytes!("../../assets/weather/setup-1.png"),"打开配置网站","在「设置 → 天气」选择和风天气。只想增加预警可选组合模式。点「配置网站」进入和风控制台。"),
(include_bytes!("../../assets/weather/setup-2.png"),"注册或登录","已有账号直接登录。第一次使用点「免费注册」，按网页提示创建开发者账号。"),
(include_bytes!("../../assets/weather/setup-3.jpeg"),"完成账号验证","填写邮箱和密码，点「下一步」完成验证。只在和风官方网站输入账号密码。"),
(include_bytes!("../../assets/weather/setup-4.png"),"创建项目","进入左侧「项目管理」，点右上角「创建项目」。已有专用项目可直接进入第 6 步。"),
(include_bytes!("../../assets/weather/setup-5.png"),"保存项目","填写一个便于辨认的名称，例如「Jino 天气」，然后点「保存」。"),
(include_bytes!("../../assets/weather/setup-6.png"),"添加凭据","打开刚保存的项目，在「凭据」区域点「创建凭据」。"),
(include_bytes!("../../assets/weather/setup-7.png"),"选择接口权限","凭据类型选 API KEY。组合模式只勾选 GeoAPI 和天气预警。和风独立模式勾选 GeoAPI 和天气预报，按需加天气预警。图中多选的空气质量可不选。点「确认」再保存。"),
(include_bytes!("../../assets/weather/setup-8.png"),"复制 API Key","点击 API KEY 右侧的复制图标，粘贴到小岛的「API Key」。注意区分凭据 ID。请妥善保管密钥。"),
(include_bytes!("../../assets/weather/setup-9.png"),"复制 API Host","在和风控制台左侧点「设置」。复制 API Host 到小岛，仅填写以 .qweatherapi.com 结尾的专属域名。"),
(include_bytes!("../../assets/weather/setup-10.png"),"测试连接并启用","回到小岛，点「测试连接」。通过后搜索城市，在下拉列表中选中区县，点「保存并启用」。检查「当前生效」，再按需开启天气预警播报。"),
];
impl State {
    fn picture(&mut self,ui:&mut egui::Ui,step:usize,z:f32,accent:Color32) {
        let (bytes,title,text)=PICTURES[step];
        ui.add_space(12.);
        ui.label(RichText::new(format!("{:02}   {title}",step+1)).size(16.*z).color(accent).strong());
        ui.add(egui::Label::new(RichText::new(text).size(14.*z)).wrap());
        // Reserve the exact aspect ratio before decoding so distant steps never
        // jump while scrolling. Only upload pictures near the visible page.
        let Some((w,h))=image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok().and_then(|r|r.into_dimensions().ok()) else{return};
        let width=ui.available_width().min(w as f32)*z;
        let size=egui::vec2(width,width*h as f32/w as f32);
        let cache=&mut self.guide_images[step];
        let near=ui.clip_rect().expand(160.).intersects(egui::Rect::from_min_size(ui.next_widget_position(),size));
        if !near { *cache=None; }
        else if cache.is_none(){
            *cache=image::load_from_memory(bytes).ok().map(|src|{
                let data=egui::ColorImage::from_rgba_unmultiplied([w as usize,h as usize],src.to_rgba8().as_raw());
                ui.ctx().load_texture(format!("qweather-instructions-{step}"),data,egui::TextureOptions::LINEAR)
            });
        }
        egui::ScrollArea::horizontal().id_salt(("guide-pic",step)).auto_shrink([false,true]).show(ui,|ui|{
            let (r,click)=ui.allocate_exact_size(egui::vec2(size.x.max(ui.available_width()),size.y),egui::Sense::click());
            if let Some(tex)=cache.as_ref(){
                egui::Image::new(tex).corner_radius(8).paint_at(ui,egui::Rect::from_center_size(r.center(),size));
                if click.on_hover_text("点击放大或还原，放大后可横向滚动").clicked(){
                    self.tutorial_zoom=if z>1.{1.}else{1.5};
                }
            }
        });
        ui.add_space(9.);
        ui.separator();
    }
}
