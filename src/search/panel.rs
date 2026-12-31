//! Shared window chrome and the command palette.
use super::*;
use crate::theme::W;
use egui::{pos2, Align, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Vec2};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) enum Page {
    #[default]
    Home,
    Recent,
    Files,
    Guide,
    More,
    Group(usize),
}
#[derive(Clone)]
pub(super) enum Action {
    Open(Item),
    Reveal(PathBuf),
    Toggle(Shortcut, bool),
    Clear,
    Back,
}
impl Action {
    fn label(&self) -> &str {
        match self {
            Self::Open(i) => i.title(),
            Self::Reveal(_) => crate::tr!("打开文件所在位置", "Open file location"),
            Self::Toggle(_, true) => crate::tr!("从开始菜单取消固定", "Unpin from Start"),
            Self::Toggle(_, false) => crate::tr!("固定到开始菜单", "Pin to Start"),
            Self::Clear => crate::tr!("清空最近打开", "Clear recent items"),
            Self::Back => crate::tr!("返回", "Back"),
        }
    }
}
#[derive(Clone, Copy)]
pub(super) struct Colors {
    pub ink: Color32,
    pub sub: Color32,
    pub hint: Color32,
    pub hover: Color32,
    pub active: Color32,
    pub line: Color32,
    pub accent: Color32,
}
impl Colors {
    pub fn new(dark: bool) -> Self {
        let gray = |v: u8, l: u8| Color32::from_gray(if dark { v } else { l });
        let shade = |v| {
            if dark {
                Color32::from_rgba_premultiplied(v, v, v, v)
            } else {
                Color32::from_black_alpha(v)
            }
        };
        Self {
            ink: gray(245, 28),
            sub: gray(178, 83),
            hint: gray(144, 100),
            hover: shade(13),
            active: shade(25),
            line: shade(24),
            accent: if dark {
                Color32::from_rgb(41, 176, 255)
            } else {
                Color32::from_rgb(0, 105, 192)
            },
        }
    }
}
pub(super) fn area(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w.max(0.), h.max(0.)))
}
pub(super) fn square(mid: Pos2, w: f32) -> Rect {
    Rect::from_center_size(mid, Vec2::splat(w))
}
pub(super) fn hit(ui: &Ui, r: Rect, key: impl std::hash::Hash) -> Response {
    ui.interact(r, ui.id().with(key), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}
// Center the actual glyph ink, including mixed Latin/CJK and two-line titles.
pub(super) fn label(
    ui: &Ui,
    r: Rect,
    s: &str,
    px: f32,
    ink: Color32,
    bold: bool,
    align: Align,
    rows: usize,
) -> f32 {
    if r.width() < 4. || s.is_empty() {
        return 0.;
    }
    let mut job =
        crate::paint::island_text(s, px, ink, if bold { W::Semibold } else { W::Regular });
    job.wrap = egui::text::TextWrapping::truncate_at_width((r.width() - 2.).max(1.));
    job.wrap.max_rows = rows;
    job.halign = align;
    let g = ui.painter().layout_job(job);
    let b = g.mesh_bounds;
    let origin = pos2(
        match align {
            Align::Min => r.left() - b.left(),
            Align::Max => r.right() - b.right(),
            Align::Center => r.center().x - b.center().x,
        },
        r.center().y - b.center().y,
    );
    ui.painter().galley(origin, g, ink);
    b.width()
}
pub(super) fn left(ui: &Ui, r: Rect, s: &str, px: f32, ink: Color32, bold: bool) -> f32 {
    label(ui, r, s, px, ink, bold, Align::Min, 1)
}
pub(super) fn chevron(ui: &Ui, c: Pos2, dir: Vec2, ink: Color32) {
    let cross = vec2(-dir.y, dir.x) * 3.6;
    ui.painter().add(egui::Shape::line(
        vec![c - cross - dir * 1.8, c + dir * 1.8, c + cross - dir * 1.8],
        Stroke::new(1.3_f32, ink),
    ));
}
fn magnifier(ui: &Ui, c: Pos2, ink: Color32, k: f32) {
    let stroke = Stroke::new(1.7 * k, ink);
    ui.painter()
        .circle_stroke(c - Vec2::splat(1.5 * k), 5.4 * k, stroke);
    ui.painter()
        .line_segment([c + Vec2::splat(2.5 * k), c + Vec2::splat(7. * k)], stroke);
}
pub(super) fn item_icon(
    ui: &Ui,
    icons: &mut crate::taskbar::art::Icons,
    item: &Item,
    r: Rect,
    colors: Colors,
) {
    let path = match item {
        Item::App(a) => Some(&a.target),
        Item::File(p) => Some(p),
        _ => None,
    };
    if let Some(path) = path {
        if crate::taskbar::system_stub(ui, r, path) {
            return;
        }
        if icons.paint(ui, path, r, r.width(), true) {
            return;
        }
        crate::visual::glyph(
            ui,
            if matches!(item, Item::File(_)) {
                "folder-input"
            } else {
                "panels-top-left"
            },
            r.shrink(r.width() * 0.09),
            colors.sub,
        );
        return;
    }
    let small = matches!(item, Item::Guide | Item::Clipboard | Item::Files);
    let mut icon = r;
    if small {
        let fill = if matches!(item, Item::Guide) {
            Color32::from_rgb(0, 158, 247)
        } else {
            Color32::from_rgb(0, 194, 181)
        };
        ui.painter().rect_filled(r, 4., fill);
        icon = r.shrink(3.);
    }
    let ink = if small { Color32::WHITE } else { colors.sub };
    match item {
        Item::Guide | Item::SystemSearch => magnifier(ui, r.center(), ink, icon.width() / 16.),
        _ => crate::visual::glyph(
            ui,
            match item {
                Item::Clipboard => "clipboard-list",
                Item::Files => "folder-input",
                Item::SystemStart => "panels-top-left",
                Item::Controls => "settings-2",
                _ => "settings",
            },
            icon,
            ink,
        ),
    }
}
impl Search {
    pub(super) fn back(&mut self) -> bool {
        if !self.actions.is_empty() {
            self.actions.clear();
            self.focus_input = true;
        } else if self.page != Page::Home || (self.start && !self.query.is_empty()) {
            self.reset();
        } else {
            return false;
        }
        true
    }
    pub(super) fn visit(&mut self, page: Page) {
        self.reset();
        self.page = page;
    }
    pub(super) fn options(&mut self, item: Option<Item>, pins: &[Shortcut]) {
        self.actions.clear();
        self.action_index = 0;
        if let Some(i) = item {
            self.actions.push(Action::Open(i.clone()));
            match i {
                Item::App(a) => {
                    let pinned = self.menu.is_pinned(&a, pins, &self.apps);
                    self.actions.push(Action::Toggle(a.clone(), pinned));
                    if a.target.is_absolute() {
                        self.actions.push(Action::Reveal(a.target));
                    }
                }
                Item::File(path) => self.actions.push(Action::Reveal(path)),
                _ => {}
            }
        }
        self.actions.extend([
            Action::Open(Item::Settings(0)),
            Action::Open(Item::Controls),
            Action::Open(Item::SystemSearch),
            Action::Open(Item::SystemStart),
        ]);
        if !self.recent.is_empty() {
            self.actions.push(Action::Clear);
        }
        self.actions.push(Action::Back);
    }
    fn perform(&mut self, a: Action, pins: &[Shortcut]) -> Option<Item> {
        self.actions.clear();
        self.focus_input = true;
        match a {
            Action::Open(item) => return Some(item),
            Action::Clear => {
                self.recent.clear();
                self.reset();
            }
            Action::Toggle(app, _) => {
                self.menu.toggle(app, pins, &self.apps);
                self.reset();
            }
            Action::Reveal(p) => {
                self.reveal = Some(p);
                self.open = self.keep_open;
            }
            Action::Back => {}
        }
        None
    }
    pub(super) fn draw_panel(
        &mut self,
        ctx: &egui::Context,
        pins: &[Shortcut],
        index: bool,
        dark: bool,
    ) -> Option<Item> {
        let mut chosen = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                *ui.visuals_mut() = if dark {
                    egui::Visuals::dark()
                } else {
                    egui::Visuals::light()
                };
                chosen = self.content(ui, pins, index);
            });
        chosen
    }
    fn input_bar(&mut self, ui: &mut Ui, r: Rect, c: Colors, index: bool) -> bool {
        let mut edit_box = r.shrink2(vec2(24., 10.));
        if self.start {
            let pill = r.shrink2(vec2(28., 17.));
            ui.painter()
                .rect_stroke(pill, 18., (1., c.line), StrokeKind::Inside);
            magnifier(ui, pill.left_center() + vec2(23., 0.), c.accent, 1.);
            edit_box = pill.shrink2(vec2(14., 0.));
            edit_box.min.x = pill.left() + 44.;
        }
        if self.page != Page::Home || !self.actions.is_empty() {
            let button = square(edit_box.left_center() + vec2(14., 0.), 28.);
            if hit(ui, button, "back")
                .on_hover_text(crate::tr!("返回  Esc", "Back  Esc"))
                .clicked()
            {
                self.back();
            }
            chevron(ui, button.center(), vec2(-1., 0.), c.ink);
            edit_box.min.x += 34.;
        }
        let hint = if self.page == Page::Files {
            crate::tr!("输入文件名", "Enter a file name")
        } else if self.start {
            crate::tr!(
                "搜索应用、设置和文档",
                "Search apps, settings and documents"
            )
        } else {
            crate::tr!(
                "搜索启动应用/文件/指令",
                "Launch apps, find files or run commands"
            )
        };
        // Paint the placeholder with the same visible-ink metrics as row labels.
        let edit = ui.put(
            edit_box,
            egui::TextEdit::singleline(&mut self.query)
                .id(ui.id().with("jino-query"))
                .frame(false)
                .margin(0)
                .char_limit(120)
                .desired_width(edit_box.width())
                .font(crate::theme::font(14., W::Regular))
                .text_color(c.ink)
                .vertical_align(Align::Center),
        );
        if self.query.is_empty() {
            left(
                ui,
                edit_box.translate(vec2(3., 0.)),
                hint,
                14.,
                c.hint,
                !self.start,
            );
        }
        if self.first
            || self.focus_input
            || (!edit.has_focus() && !ui.input(|i| i.pointer.any_down()))
        {
            edit.request_focus();
            self.first = false;
            self.focus_input = false;
        }
        if edit.changed() {
            if self.page != Page::Files {
                self.page = Page::Home;
            }
            self.actions.clear();
            self.selection = 0;
            self.scroll_home = true;
            self.files.clear();
            self.pending = false;
            self.failed = false;
            self.changed = (index && !self.query.trim().is_empty()).then(Instant::now);
        }
        ui.input(|i| i.key_pressed(Key::Enter)) && (edit.has_focus() || edit.lost_focus())
    }

    pub(super) fn content(&mut self, ui: &mut Ui, pins: &[Shortcut], index: bool) -> Option<Item> {
        ui.style_mut().center_control_ink = true;
        let dark = ui.visuals().dark_mode;
        let c = Colors::new(dark);
        let r = ui.available_rect_before_wrap();
        let top = area(
            r.left(),
            r.top(),
            r.width(),
            if self.start { 66. } else { 68. },
        );
        let bot = area(
            r.left(),
            r.bottom() - if self.start { 64. } else { 48. },
            r.width(),
            if self.start { 64. } else { 48. },
        );
        let body = Rect::from_min_max(top.left_bottom(), bot.right_top());
        let radius = if self.start { 12. } else { 16. };
        let base = match (dark, self.start) {
            (true, true) => Color32::from_rgba_unmultiplied(39, 39, 39, 251),
            (true, false) => Color32::from_rgba_unmultiplied(31, 36, 44, 247),
            (false, _) => Color32::from_rgba_unmultiplied(247, 249, 252, 250),
        };
        ui.painter().rect_filled(r, radius, base);
        if self.start {
            let strip = if dark {
                Color32::from_black_alpha(42)
            } else {
                Color32::from_black_alpha(9)
            };
            ui.painter().rect_filled(
                top,
                egui::CornerRadius {
                    nw: 12,
                    ne: 12,
                    sw: 0,
                    se: 0,
                },
                strip,
            );
            ui.painter().rect_filled(
                bot,
                egui::CornerRadius {
                    nw: 0,
                    ne: 0,
                    sw: 12,
                    se: 12,
                },
                strip,
            );
        }
        ui.painter()
            .rect_stroke(r, radius, (1., c.line), StrokeKind::Inside);
        for y in [top.bottom(), bot.top()] {
            ui.painter().hline(
                r.x_range(),
                y,
                (
                    1.,
                    if self.start {
                        Color32::from_black_alpha(36)
                    } else {
                        c.line
                    },
                ),
            );
        }
        // Capture Ctrl+K before TextEdit interprets it as delete-to-end.
        let mut options = ui.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, Key::K));
        let mut enter = self.input_bar(ui, top, c, index);
        self.poll(ui.ctx(), index);
        let mut chosen = None;
        if self.start {
            chosen = self.start_footer(ui, bot, c);
        } else {
            self.footer(ui, bot, c, &mut enter, &mut options);
        }
        let inner = body;
        ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
            ui.set_clip_rect(inner);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let showing_actions = !self.actions.is_empty();
            if showing_actions && options {
                self.back();
                return;
            }
            let mut scroll = egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .id_salt(("body", self.page, self.start, showing_actions))
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
            if std::mem::take(&mut self.scroll_home) {
                scroll = scroll.vertical_scroll_offset(0.);
            }
            scroll.show(ui, |ui| {
                let pick = if showing_actions {
                    self.action_list(ui, pins, enter, c)
                } else if self.start
                    && self.query.trim().is_empty()
                    && matches!(self.page, Page::Home | Page::Group(_) | Page::More)
                {
                    self.start_body(ui, pins, enter, options, c)
                } else {
                    self.results(ui, pins, index, enter, options, c)
                };
                if pick.is_some() {
                    chosen = pick;
                }
            });
        });
        match chosen {
            Some(Item::Guide) => {
                self.visit(Page::Guide);
                None
            }
            Some(Item::Files) => {
                self.visit(Page::Files);
                None
            }
            x => x,
        }
    }
    fn footer(&mut self, ui: &Ui, r: Rect, c: Colors, enter: &mut bool, options: &mut bool) {
        let mid = r.center();
        let button = |x, w| Rect::from_center_size(pos2(x, mid.y), vec2(w, 32.));
        let hover = |b: Rect, key: &str| {
            let res = hit(ui, b, key);
            if res.hovered() {
                ui.painter().rect_filled(b, 6., c.hover);
            }
            res
        };
        let history = button(r.left() + 36., 36.);
        if hover(history, "recent")
            .on_hover_text(crate::tr!("最近打开", "Recently opened"))
            .clicked()
        {
            self.visit(if self.page == Page::Recent {
                Page::Home
            } else {
                Page::Recent
            });
        }
        let ink = if self.page == Page::Recent {
            c.accent
        } else {
            c.hint
        };
        for dy in [-5., 0., 5.] {
            let p = history.center() + vec2(0., dy);
            ui.painter().circle_filled(p - vec2(6., 0.), 1., ink);
            ui.painter()
                .line_segment([p - vec2(2.5, 0.), p + vec2(7., 0.)], (1.6, ink));
        }
        let pin = button(r.right() - 35., 34.);
        if hover(pin, "keep")
            .on_hover_text(crate::tr!("固定搜索窗口", "Keep search open"))
            .clicked()
        {
            self.keep_open = !self.keep_open;
        }
        let stroke = Stroke::new(1.5_f32, if self.keep_open { c.accent } else { c.hint });
        let m = pin.center();
        ui.painter().add(egui::Shape::line(
            [
                (-5., -2.),
                (0., -3.),
                (3., -7.),
                (7., -3.),
                (3., 0.),
                (2., 5.),
                (-5., -2.),
            ]
            .map(|(x, y)| m + vec2(x, y))
            .to_vec(),
            stroke,
        ));
        ui.painter()
            .line_segment([m + vec2(-2., 2.), m + vec2(-7., 7.)], stroke);
        let compact = r.width() < 380.;
        let action = button(
            r.right() - if compact { 106. } else { 137. },
            if compact { 84. } else { 136. },
        );
        let open = button(
            action.left() - if compact { 41. } else { 55. },
            if compact { 70. } else { 96. },
        );
        if hover(action, "operations").clicked() {
            *options = true;
        }
        if hover(open, "open").clicked() {
            *enter = true;
        }
        let keycap = |x: f32, w: f32, s: &str| {
            let b = button(x, w).shrink2(vec2(0., 5.));
            ui.painter().rect_filled(b, 4., c.active);
            label(ui, b, s, 11., c.sub, true, Align::Center, 1);
        };
        if !compact {
            for x in [action.left() - 4., action.right() + 4.] {
                ui.painter()
                    .vline(x, (mid.y - 8.)..=(mid.y + 8.), (1., c.line));
            }
            keycap(action.center().x + 13., 30., "Ctrl");
            keycap(action.center().x + 41., 22., "K");
        }
        label(
            ui,
            if compact {
                action
            } else {
                action.translate(vec2(-30., 0.))
            },
            crate::tr!("操作", "Actions"),
            13.,
            c.sub,
            false,
            Align::Center,
            1,
        );
        label(
            ui,
            open.translate(vec2(-13., 0.)),
            crate::tr!("打开", "Open"),
            13.,
            c.ink,
            false,
            Align::Center,
            1,
        );
        let p = open.center() + vec2(19., 0.);
        ui.painter().rect_filled(square(p, 22.), 4., c.active);
        ui.painter().add(egui::Shape::line(
            vec![
                p + vec2(3., -4.),
                p + vec2(6., -4.),
                p + vec2(6., 2.),
                p + vec2(-6., 2.),
            ],
            Stroke::new(1.3_f32, c.sub),
        ));
        chevron(ui, p + vec2(-5., 2.), vec2(-1., 0.), c.sub);
    }
    fn advance(ui: &Ui, selection: &mut usize, n: usize) -> bool {
        let (up, down) = ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown)));
        let len = n.max(1);
        *selection = (*selection).min(len - 1);
        if up {
            *selection = (*selection + len - 1) % len;
        }
        if down {
            *selection = (*selection + 1) % len;
        }
        up || down
    }
    fn heading(ui: &mut Ui, text: &str, c: Colors, h: f32) {
        let r = ui
            .allocate_space(vec2(ui.available_width(), h))
            .1
            .shrink2(vec2(24., 0.));
        left(ui, r, text, 13., c.sub, true);
    }
    fn action_list(
        &mut self,
        ui: &mut Ui,
        pins: &[Shortcut],
        enter: bool,
        c: Colors,
    ) -> Option<Item> {
        Self::heading(ui, crate::tr!("操作", "Actions"), c, 46.);
        let moved = Self::advance(ui, &mut self.action_index, self.actions.len());
        for (k, a) in self.actions.iter().enumerate() {
            let r = ui
                .allocate_space(vec2(ui.available_width(), 50.))
                .1
                .shrink2(vec2(24., 0.));
            let res = hit(ui, r, ("act", k));
            let selected = k == self.action_index;
            if selected && moved {
                res.scroll_to_me(None);
            }
            if selected || res.hovered() {
                ui.painter()
                    .rect_filled(r, 8., if selected { c.active } else { c.hover });
            }
            left(ui, r.shrink2(vec2(12., 0.)), a.label(), 14., c.ink, false);
            if res.clicked() || selected && enter {
                return self.perform(a.clone(), pins);
            }
        }
        None
    }
    fn suggestions(&self, pins: &[Shortcut]) -> Vec<Item> {
        let mut items = vec![Item::Clipboard];
        let names = [
            "microsoft edge",
            "微信",
            "qq",
            "wps office",
            "google chrome",
            "firefox",
        ];
        let candidates = self
            .recent
            .iter()
            .filter_map(|i| if let Item::App(a) = i { Some(a) } else { None })
            .chain(names.iter().filter_map(|n| {
                self.apps
                    .iter()
                    .chain(pins)
                    .find(|a| a.label.eq_ignore_ascii_case(n))
            }))
            .chain(pins)
            .chain(&self.apps);
        for a in candidates {
            if !items
                .iter()
                .any(|i| matches!(i,Item::App(b) if a.target==b.target||a.label==b.label))
            {
                items.push(Item::App(a.clone()));
            }
            if items.len() == 5 {
                break;
            }
        }
        items.insert(items.len().min(2), Item::Files);
        items
    }

    fn results(
        &mut self,
        ui: &mut Ui,
        pins: &[Shortcut],
        index: bool,
        enter: bool,
        options: bool,
        c: Colors,
    ) -> Option<Item> {
        let empty = self.query.trim().is_empty();
        let welcome = empty && self.page == Page::Home;
        let items = if welcome {
            Self::heading(ui, crate::tr!("欢迎使用", "Welcome"), c, 48.);
            let mut items = vec![Item::Guide];
            items.extend(self.suggestions(pins));
            items
        } else if self.page == Page::Guide {
            Self::heading(ui, Item::Guide.title(), c, 48.);
            for s in [
                crate::tr!(
                    "Alt + 空格    在鼠标所在屏幕打开搜索",
                    "Alt + Space    Search on the display under the pointer"
                ),
                crate::tr!(
                    "直接输入名称，查找本机应用、小岛设置或指令",
                    "Type a name to find apps, Jino settings or commands"
                ),
                crate::tr!(
                    "↑  ↓    选择结果，按 Enter 打开",
                    "Up / Down    Choose a result, then press Enter"
                ),
                crate::tr!(
                    "Ctrl + K    查看操作，固定应用或打开文件位置",
                    "Ctrl + K    Pin an app or open its location"
                ),
                crate::tr!(
                    "点击左下角查看本次运行中打开的项目",
                    "Use the list button for items opened this session"
                ),
                crate::tr!(
                    "点击右下角图钉，让搜索窗口保持打开",
                    "Pin the search window to keep it open"
                ),
                crate::tr!(
                    "按 Esc 返回，或关闭搜索窗口",
                    "Esc    Go back or close search"
                ),
            ] {
                let r = ui
                    .allocate_space(vec2(ui.available_width(), 46.))
                    .1
                    .shrink2(vec2(36., 0.));
                label(ui, r, s, 14., c.ink, false, Align::Min, 2);
            }
            vec![Item::Settings(0)]
        } else {
            let heading = if self.page == Page::Recent {
                crate::tr!("最近打开 · 本次运行", "Recently opened this session")
            } else if self.failed {
                crate::tr!("文件索引暂不可用", "File index unavailable")
            } else if self.pending || self.changed.is_some() {
                crate::tr!("正在查找文件…", "Searching files…")
            } else if self.page == Page::Files {
                Item::Files.title()
            } else if !index {
                crate::tr!("应用、设置和指令", "Apps, settings and commands")
            } else {
                crate::tr!("搜索结果", "Results")
            };
            Self::heading(ui, heading, c, 48.);
            let mut items = self.entries(pins);
            if self.page == Page::Files && !index {
                Self::heading(
                    ui,
                    crate::tr!(
                        "在搜索设置中开启 Everything 文件搜索",
                        "Enable Everything in search settings"
                    ),
                    c,
                    40.,
                );
                items.push(Item::Settings(0));
                items.push(Item::SystemSearch);
            } else if self.page == Page::Files && empty {
                Self::heading(
                    ui,
                    crate::tr!(
                        "在上方输入文件名，右键结果可打开文件位置",
                        "Enter a file name above. Right-click to locate it."
                    ),
                    c,
                    46.,
                );
            } else if items.is_empty() && !self.pending && self.changed.is_none() {
                Self::heading(
                    ui,
                    if empty {
                        crate::tr!("暂无记录", "No recent items")
                    } else {
                        crate::tr!("没有找到匹配项", "No results")
                    },
                    c,
                    48.,
                );
                if !index && !empty {
                    items.push(Item::Files);
                }
            }
            items
        };
        let moved = Self::advance(ui, &mut self.selection, items.len());
        if options {
            self.options(items.get(self.selection).cloned(), pins);
            return None;
        }
        let mut pick = None;
        for (i, item) in items.iter().enumerate() {
            if welcome && i == 1 {
                Self::heading(ui, crate::tr!("常用推荐", "Suggested"), c, 46.);
            }
            let r = ui
                .allocate_space(vec2(ui.available_width(), 56.))
                .1
                .shrink2(vec2(24., 0.));
            let row = hit(ui, r, ("entry", i));
            if moved && i == self.selection {
                row.scroll_to_me(None);
            }
            if row.hovered() && ui.input(|i| i.pointer.delta() != Vec2::ZERO) && !moved {
                self.selection = i;
            }
            if row.clicked() || enter && i == self.selection {
                pick = Some(item.clone());
            }
            if !ui.is_rect_visible(r) {
                continue;
            }
            if row.secondary_clicked() {
                self.selection = i;
                if let Item::File(p) = item {
                    self.reveal = Some(p.clone());
                    self.open = self.keep_open;
                } else {
                    self.options(Some(item.clone()), pins);
                }
            }
            if i == self.selection || row.hovered() {
                ui.painter().rect_filled(
                    r,
                    8.,
                    if i == self.selection {
                        c.active
                    } else {
                        c.hover
                    },
                );
            }
            let icon = square(r.left_center() + vec2(22., 0.), 20.);
            item_icon(ui, &mut self.icons, item, icon, c);
            let mut name = r;
            name.min.x += 38.;
            name.max.x -= 12.;
            let mut tag = name;
            let guide = matches!(item, Item::Guide);
            let sub = if matches!(item, Item::Settings(0))
                && (self.page == Page::Files || self.page == Page::Guide)
            {
                crate::tr!("搜索设置", "Search settings")
            } else {
                item.kind()
            };
            let budget = (sub.chars().count() as f32 * 14. + 6.).min(name.width() * 0.4);
            name.max.x -= budget + 12.;
            let width = left(ui, name, item.title(), 14., c.ink, true);
            tag.min.x += width + 14.;
            label(
                ui,
                tag,
                sub,
                14.,
                c.hint,
                true,
                if guide { Align::Max } else { Align::Min },
                1,
            );
            if let Item::File(path) = item {
                row.on_hover_text(path.to_string_lossy());
            } else if width >= name.width() - 16. {
                row.on_hover_text(item.title());
            }
        }
        pick
    }
}
