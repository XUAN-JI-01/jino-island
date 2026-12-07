//! Run the shipping UI against synthetic frame data; the desktop shell is never instantiated.
use crate::raster::Raster;
use daozai::{
    app::{App, Cmd, Env, Options, WIN_H, WIN_W},
    lyrics,
    smtc::{NowPlaying, Transport},
};
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
use std::path::Path;

pub(crate) const HZ: u32 = 60;
const TITLE: &str = "晴天的工作台";
const ARTIST: &str = "Jino · 演示音轨";
const LYRICS:&str="[00:00.00]让桌面留一束光\n[00:03.00]写下今天的第一行\n[00:07.50]轻轻合拢，再次出发\n[00:13.00]街角正好有晴朗\n[00:18.50]这一刻，节奏刚好\n[00:25.00]抬头望窗外的光\n[00:31.00]让好奇多停一秒\n";

#[derive(Clone, Copy)]
pub(crate) struct Canvas {
    pub pixels: [u32; 2],
    pub scale: f32,
}
impl Canvas {
    pub const GALLERY: Self = Self {
        pixels: [1280, 380],
        scale: 1.45,
    };
    pub const MOVIE: Self = Self {
        pixels: [1600, 500],
        scale: 2.0,
    };
    fn logical(self) -> Vec2 {
        Vec2::new(self.pixels[0] as f32, self.pixels[1] as f32) / self.scale
    }
    pub fn center(self) -> f32 {
        self.logical().x * 0.5
    }
}

pub(crate) struct Picture {
    renderer: Raster,
    background: Vec<[f32; 4]>,
    pub bytes: Vec<u8>,
}
impl Picture {
    pub fn new(canvas: Canvas) -> Self {
        let [w, h] = canvas.pixels.map(|v| v as usize);
        let background = (0..h)
            .flat_map(|y| {
                let fy = y as f32 / h as f32;
                (0..w).map(move |x| {
                    let fx = x as f32 / w as f32;
                    let ribbon = (fy - 0.68 + ((fx - 0.25) * 4.0).sin() * 0.20).abs();
                    let light = (1. - 2.7 * ribbon).clamp(0., 1.).powi(2);
                    let aqua = (1. - (fx - 0.64).abs() * 2.).max(0.);
                    [
                        0.06 + light * 0.08,
                        0.09 + 0.19 * aqua * light,
                        0.16 + 0.16 * light + fx * 0.04,
                        1.,
                    ]
                })
            })
            .collect();
        Self {
            renderer: Raster::new(w, h),
            background,
            bytes: Vec::with_capacity(w * h * 4),
        }
    }
    pub fn capture(&mut self, ctx: &egui::Context, frame: egui::FullOutput, paint: bool) {
        self.renderer.update_textures(&frame.textures_delta);
        if paint {
            self.renderer.buf.copy_from_slice(&self.background);
            self.renderer.draw(
                &ctx.tessellate(frame.shapes, frame.pixels_per_point),
                frame.pixels_per_point,
            );
            self.renderer.to_rgba8(&mut self.bytes);
        }
        self.renderer.free_textures(&frame.textures_delta);
    }
}

#[derive(Default)]
pub(crate) struct Pointer<'a> {
    pub at: Option<Pos2>,
    pub button: Option<bool>,
    pub click_age: Option<f32>,
    pub text: Option<&'a str>,
    pub enter: bool,
    pub file: Option<&'a Path>,
    pub drop_file: bool,
}
fn draw_pointer(p: &egui::Painter, at: Pos2, cursor: &Pointer<'_>) {
    if let Some(time) = cursor.click_age.filter(|t| *t < 0.35) {
        let k = (1. - time / 0.35).clamp(0., 1.);
        p.circle_stroke(
            at,
            4. + 15. * (1. - k),
            Stroke::new(1.4_f32, Color32::from_white_alpha((150. * k) as u8)),
        );
    }
    if cursor.file.is_some() && !cursor.drop_file {
        let icon = Rect::from_min_size(at + Vec2::new(12., 13.), Vec2::new(23., 28.));
        p.rect_filled(icon, 4., Color32::from_rgb(225, 235, 240));
        for y in [8., 13., 18.] {
            p.line_segment(
                [
                    icon.left_top() + Vec2::new(5., y),
                    icon.left_top() + Vec2::new(16., y),
                ],
                (1.2, Color32::from_rgb(99, 120, 141)),
            );
        }
    }
    let offset = |x, y| at + Vec2::new(x, y);
    p.add(egui::Shape::convex_polygon(
        vec![at, offset(1., 15.), offset(4.2, 11.), offset(11., 10.)],
        Color32::WHITE,
        Stroke::new(1.0_f32, Color32::from_gray(39)),
    ));
    p.line_segment([offset(5., 10.6), offset(8., 16.6)], (3., Color32::WHITE));
}

pub(crate) struct Stage {
    pub app: App,
    pub ctx: egui::Context,
    canvas: Canvas,
    window: Rect,
    hit: Rect,
    inside: bool,
    media: NowPlaying,
    cursor_visible: bool,
    last_time: f64,
}
impl Stage {
    pub fn new(canvas: Canvas, cursor_visible: bool) -> Self {
        let ctx = egui::Context::default();
        let mut app = App::new(
            &ctx,
            Options {
                fetch_lyrics: false,
                pet_idle: if cursor_visible { 4. } else { 45. },
            },
        );
        app.settings.pet = true;
        app.settings.system_notify = false;
        app.settings.read_notifications = true;
        app.settings.wechat_notifications = true;
        // Export the user-facing page. Hover diagnostics may include an absolute sample path.
        ctx.style_mut(|style| style.interaction.tooltip_delay = 120.);
        app.set_lyrics(TITLE, ARTIST, 126., lyrics::parse_lrc(LYRICS));
        let media = NowPlaying {
            title: TITLE.into(),
            artist: ARTIST.into(),
            duration: 126.,
            playing: false,
            position: 0.,
            ..Default::default()
        };
        let window = Rect::from_min_size(
            Pos2::new(canvas.center() - WIN_W * 0.5, 0.),
            Vec2::new(WIN_W, WIN_H),
        );
        Self {
            app,
            ctx,
            canvas,
            window,
            media,
            inside: false,
            cursor_visible,
            last_time: 0.,
            hit: Rect::NOTHING,
        }
    }
    pub fn play(&mut self) {
        self.media.playing = true;
    }
    pub fn frame(
        &mut self,
        number: u32,
        idle: f64,
        pointer: &Pointer<'_>,
        settings: bool,
    ) -> egui::FullOutput {
        let t = f64::from(number) / f64::from(HZ);
        if self.media.playing {
            self.media.position =
                (self.media.position + t - self.last_time).clamp(0., self.media.duration);
        }
        self.last_time = t;
        let env = Env {
            t,
            clock: format!("14:20:{:02}", number / HZ % 60),
            today: "2026-10-28".into(),
            date: "10月28日 周三".into(),
            battery: Some(76),
            charging: true,
            network: Some(true),
            volume: Some((62, false)),
            bt_ready: true,
            media: self.media.clone(),
            cursor: pointer.at,
            idle_seconds: Some(idle),
            recording: true,
            ..Default::default()
        };
        let mut input = egui::RawInput {
            time: Some(t),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.canvas.logical())),
            predicted_dt: 1. / HZ as f32,
            focused: true,
            ..Default::default()
        };
        input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(self.canvas.scale);
        let inside = pointer.at.is_some_and(|at| self.hit.contains(at));
        if let Some(at) = pointer.at.filter(|_| inside) {
            input.events.push(egui::Event::PointerMoved(at));
            if let Some(pressed) = pointer.button {
                input.events.push(egui::Event::PointerButton {
                    pos: at,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: Default::default(),
                });
            }
            if let Some(path) = pointer.file {
                if pointer.drop_file {
                    input.dropped_files.push(egui::DroppedFile {
                        path: Some(path.into()),
                        ..Default::default()
                    });
                } else {
                    input.hovered_files.push(egui::HoveredFile {
                        path: Some(path.into()),
                        ..Default::default()
                    });
                }
            }
        } else if self.inside {
            input.events.push(egui::Event::PointerGone);
        }
        self.inside = inside;
        if let Some(text) = pointer.text {
            input.events.push(egui::Event::Text(text.into()));
        }
        if pointer.enter {
            for pressed in [true, false] {
                input.events.push(egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Default::default(),
                });
            }
        }
        let frame = self.ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    let frame = self.app.frame(ui, self.window, &env);
                    self.hit = frame.hit.translate(self.window.min.to_vec2());
                    // The recorder implements the virtual music device only. Desktop side effects have no executor.
                    for cmd in frame.cmds {
                        if let Cmd::Media(action) = cmd {
                            match action {
                                Transport::Toggle => self.media.playing = !self.media.playing,
                                Transport::Seek(s) => {
                                    self.media.position = s.clamp(0., self.media.duration)
                                }
                                Transport::Next | Transport::Prev => self.media.position = 0.,
                                Transport::SetVolume(level) => {
                                    self.media.volume = Some((level, false))
                                }
                                Transport::SetMute(mute) => {
                                    self.media.volume =
                                        Some((self.media.volume.map_or(62, |v| v.0), mute))
                                }
                            }
                        }
                    }
                });
            if settings {
                self.app.settings_ui(ctx, false);
            }
            if let Some(at) = pointer.at.filter(|_| self.cursor_visible) {
                draw_pointer(
                    &ctx.layer_painter(egui::LayerId::new(
                        egui::Order::Debug,
                        egui::Id::new("record-pointer"),
                    )),
                    at,
                    pointer,
                );
            }
        });
        frame
    }
}
