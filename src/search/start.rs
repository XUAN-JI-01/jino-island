//! Start has its own pins. It never modifies home shortcuts or the taskbar.
use super::panel::{area, chevron, hit, item_icon, label, left, square, Colors};
use super::*;
use egui::{pos2, Align, Rect, Stroke};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, sync::Arc};
// Keep only indices into the installed app list. Repainting a hovered item
// should not re-sort or re-classify thousands of shortcuts.
#[derive(Default)]
struct Library {
    inputs: Vec<Shortcut>,
    pinned: Vec<Shortcut>,
    all: Vec<usize>,
    groups: [Vec<usize>; 6],
}

pub(super) struct Catalog {
    pub apps: Vec<Shortcut>,
    pub added: Vec<Shortcut>,
}
impl Catalog {
    pub fn scan() -> Self {
        let apps = engine::applications();
        let mut by_date: Vec<_> = apps
            .iter()
            .filter_map(|a| {
                let when = std::fs::metadata(&a.target).ok()?.created().ok()?;
                Some((when, a))
            })
            .collect();
        by_date.sort_by_key(|(t, _)| std::cmp::Reverse(*t));
        let added = by_date
            .into_iter()
            .take(18)
            .map(|(_, a)| a.clone())
            .collect();
        Self { apps, added }
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Preferences {
    pins: Option<Vec<Shortcut>>,
    compact: bool,
    alphabetic: bool,
}
#[derive(Default)]
pub(super) struct Menu {
    prefs: Preferences,
    cache: Option<Arc<Library>>,
    path: Option<PathBuf>,
    user: String,
    pub added: Vec<Shortcut>,
    tiles: crate::taskbar::art::Icons,
    recommendations: crate::taskbar::art::Icons,
    keyboard: bool,
    save_failed: bool,
}
fn category(a: &Shortcut) -> usize {
    let name = a.label.to_lowercase();
    for (i, keywords) in [
        &[
            "edge",
            "chrome",
            "微信",
            "qq",
            "telegram",
            "firefox",
            "钉钉",
            "会议",
            "浏览器",
            "outlook",
            "teams",
            "discord",
            "飞书",
        ][..],
        &[
            "adobe",
            "illustrator",
            "photoshop",
            "绘图",
            "画图",
            "画笔",
            "图像",
            "figma",
            "设计",
            "blender",
            "cinema",
            "3ds",
            "studio max",
            "截图",
        ],
        &[
            "gpt",
            "codex",
            "claude",
            "kimi",
            "copilot",
            "豆包",
            "workbuddy",
            "terminal",
            "终端",
            "powershell",
            "开发",
            "python",
            "code",
            "git",
            "node.js",
            "studio",
            "dev",
        ],
        &[
            "office",
            "wps",
            "excel",
            "word",
            "pdf",
            "记事",
            "笔记",
            "文档",
            "notepad",
            "powerpoint",
            "邮件",
            "表格",
            "onenote",
        ],
        &[
            "音乐", "视频", "media", "影音", "player", "游戏", "play", "steam", "spotify",
            "bilibili", "录音", "movie", "电影",
        ],
    ]
    .iter()
    .enumerate()
    {
        if keywords.iter().any(|k| name.contains(k)) {
            return i;
        }
    }
    5
}
fn category_name(i: usize) -> &'static str {
    [
        crate::tr!("社交与网络", "Social & web"),
        crate::tr!("创意设计", "Creativity"),
        crate::tr!("开发与 AI", "Development & AI"),
        crate::tr!("办公效率", "Productivity"),
        crate::tr!("影音娱乐", "Entertainment"),
        crate::tr!("工具与其他", "Utilities & more"),
    ][i]
}
fn eligible(a: &Shortcut) -> bool {
    let label = a.label.to_lowercase();
    ![
        "卸载",
        "uninstall",
        "remove ",
        "readme",
        "帮助",
        "help",
        "license",
        "文档说明",
        "website",
        "read me",
    ]
    .iter()
    .any(|k| label.contains(k))
}
impl Menu {
    pub fn invalidate(&mut self) {
        self.cache = None;
    }
    fn library(&mut self, pins: &[Shortcut], apps: &[Shortcut]) -> Arc<Library> {
        if let Some(cache) = &self.cache {
            if cache.inputs == pins {
                return Arc::clone(cache);
            }
        }
        let mut seen = HashSet::new();
        let mut data = Library {
            inputs: pins.to_vec(),
            pinned: self.pinned(pins, apps),
            ..Default::default()
        };
        for (i, a) in pins.iter().chain(apps).enumerate() {
            if seen.insert(&a.target) {
                data.all.push(i);
            }
        }
        let get = |i: usize| {
            if i < pins.len() {
                &pins[i]
            } else {
                &apps[i - pins.len()]
            }
        };
        data.all
            .sort_by_cached_key(|&i| get(i).label.to_lowercase());
        for &i in &data.all {
            data.groups[category(get(i))].push(i);
        }
        let library = Arc::new(data);
        self.cache = Some(library.clone());
        library
    }
    pub fn load(&mut self) {
        if self.path.is_some() {
            return;
        }
        self.user = std::env::var("USERNAME").unwrap_or_default();
        let path = crate::model::config_dir().join("start-menu.json");
        self.prefs = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        self.path = Some(path);
    }
    fn save(&mut self) {
        if let Some(path) = &self.path {
            self.save_failed = serde_json::to_vec(&self.prefs)
                .ok()
                .is_none_or(|bytes| crate::model::atomic_write(path, &bytes).is_err());
        }
    }
    fn pinned(&self, pins: &[Shortcut], apps: &[Shortcut]) -> Vec<Shortcut> {
        if let Some(custom) = &self.prefs.pins {
            return custom.clone();
        }
        let favorite = [
            "microsoft edge",
            "outlook",
            "微信",
            "qq",
            "钉钉",
            "google chrome",
            "firefox",
            "chatgpt",
            "wps office",
            "百度网盘",
            "visual studio code",
            "终端",
            "网易云音乐",
        ];
        let mut list: Vec<Shortcut> = vec![];
        let sorted = favorite
            .iter()
            .filter_map(|name| apps.iter().find(|a| a.label.eq_ignore_ascii_case(name)));
        for a in pins
            .iter()
            .chain(sorted)
            .chain(apps.iter().filter(|a| eligible(a)))
        {
            if !list
                .iter()
                .any(|b| a.target == b.target || a.label.eq_ignore_ascii_case(&b.label))
            {
                list.push(a.clone());
                if list.len() == 22 {
                    break;
                }
            }
        }
        list
    }
    pub fn is_pinned(&self, app: &Shortcut, pins: &[Shortcut], apps: &[Shortcut]) -> bool {
        self.pinned(pins, apps)
            .iter()
            .any(|a| a.target == app.target)
    }
    pub fn toggle(&mut self, app: Shortcut, pins: &[Shortcut], apps: &[Shortcut]) {
        let mut list = self.pinned(pins, apps);
        if let Some(index) = list.iter().position(|a| a.target == app.target) {
            list.remove(index);
        } else {
            list.insert(0, app);
        }
        self.prefs.pins = Some(list);
        self.invalidate();
        self.save();
    }
}

fn section(ui: &mut Ui, c: Colors, title: &str, action: &str, dir: egui::Vec2, h: f32) -> bool {
    let r = ui.allocate_space(vec2(ui.available_width(), h)).1;
    let pad = (r.width() * 0.073).min(60.);
    let edge = r.shrink2(vec2(pad, 0.));
    let w = (action.chars().count() as f32 * 13. + 36.).min(edge.width() * 0.56);
    let btn = area(edge.right() - w, edge.center().y - 16., w + 8., 32.);
    left(
        ui,
        area(edge.left(), edge.top(), edge.width() - w - 6., h),
        title,
        14.,
        c.ink,
        true,
    );
    if action.is_empty() {
        return false;
    }
    let res = hit(ui, btn, ("section", title));
    if res.hovered() {
        ui.painter().rect_filled(btn, 6., c.hover);
    }
    label(
        ui,
        area(btn.left(), btn.top(), w - 16., 32.),
        action,
        13.,
        c.ink,
        false,
        Align::Max,
        1,
    );
    chevron(ui, edge.right_center() - vec2(3., 0.), dir, c.ink);
    res.clicked()
}
fn app_columns(width: f32) -> usize {
    ((width - 48.) / 90.).floor().clamp(2., 8.) as usize
}

impl Search {
    pub(super) fn start_footer(&mut self, ui: &Ui, r: Rect, c: Colors) -> Option<Item> {
        let pad = (r.width() * 0.073).min(60.);
        let m = r.left_center() + vec2(pad + 16., 0.);
        let b = area(
            m.x - 24.,
            m.y - 22.,
            (r.width() - 2. * pad - 50.).min(260.),
            44.,
        );
        let profile = hit(ui, b, "account");
        if profile.hovered() {
            ui.painter().rect_filled(b, 6., c.hover);
        }
        let fg = Color32::from_gray(142);
        ui.painter().circle_filled(m, 16., Color32::from_gray(248));
        ui.painter().circle_filled(m - vec2(0., 4.5), 5., fg);
        ui.painter().rect_filled(
            Rect::from_center_size(m + vec2(0., 5.5), vec2(16., 8.)),
            4.,
            fg,
        );
        let user = if self.menu.user.is_empty() {
            crate::tr!("本地账户", "Local account")
        } else {
            &self.menu.user
        };
        left(
            ui,
            area(m.x + 28., b.top(), b.width() - 54., b.height()),
            user,
            12.,
            c.ink,
            false,
        );
        let p = r.right_center() - vec2(pad + 4., 0.);
        let power = hit(ui, square(p, 40.), "power");
        if power.hovered() {
            ui.painter().rect_filled(power.rect, 6., c.hover);
        }
        let arc = (0..=32)
            .map(|i| {
                let angle = 0.58 + i as f32 * (std::f32::consts::TAU - 1.16) / 32.;
                p + vec2(angle.sin(), -angle.cos()) * 7.
            })
            .collect();
        ui.painter()
            .add(egui::Shape::line(arc, Stroke::new(1.3_f32, c.ink)));
        ui.painter()
            .line_segment([p - vec2(0., 8.), p], (1.5, c.ink));
        if profile
            .on_hover_text(crate::tr!("账户设置", "Account settings"))
            .clicked()
        {
            return Some(Item::App(Shortcut {
                label: crate::tr!("账户设置", "Account settings").into(),
                target: "ms-settings:yourinfo".into(),
            }));
        }
        if power
            .on_hover_text(crate::tr!("电源设置", "Power settings"))
            .clicked()
        {
            return Some(Item::App(Shortcut {
                label: crate::tr!("电源设置", "Power settings").into(),
                target: "ms-settings:powersleep".into(),
            }));
        }
        None
    }
    fn recommended(&self, pins: &[Shortcut]) -> Vec<(Item, &'static str)> {
        let mut list: Vec<_> = self
            .recent
            .iter()
            .filter(|item| matches!(item, Item::App(_) | Item::File(_)))
            .map(|item| (item.clone(), crate::tr!("最近打开", "Recently opened")))
            .collect();
        for (apps, sub) in [
            (
                &self.menu.added[..],
                crate::tr!("最近添加", "Recently added"),
            ),
            (pins, crate::tr!("本地应用", "Local app")),
        ] {
            for a in apps {
                if list.len() >= 18 {
                    break;
                }
                if eligible(a) && !list.iter().any(|(i, _)| i.title() == a.label) {
                    list.push((Item::App(a.clone()), sub));
                }
            }
        }
        list
    }
    pub(super) fn start_body(
        &mut self,
        ui: &mut Ui,
        pins: &[Shortcut],
        enter: bool,
        options: bool,
        c: Colors,
    ) -> Option<Item> {
        let cols = app_columns(ui.available_width());
        let library = self.menu.library(pins, &self.apps);
        let pinned = &library.pinned;
        let mut selected = None;
        let mut context = None;
        let mut offset = 0;
        let mut focus = None;
        let mut groups = false;
        let delta = ui.input(|i| {
            if i.key_pressed(Key::ArrowDown) {
                cols as isize
            } else if i.key_pressed(Key::ArrowUp) {
                -(cols as isize)
            } else if i.key_pressed(Key::ArrowLeft) {
                -1
            } else if i.key_pressed(Key::ArrowRight) {
                1
            } else {
                0
            }
        });
        if delta != 0 {
            self.menu.keyboard = true;
            self.selection = self.selection.saturating_add_signed(delta);
        } else if ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
            self.menu.keyboard = false;
        }
        let up = vec2(0., -1.);
        let down = -up;

        let home = self.page == Page::Home;
        let more = self.page == Page::More;
        let group = if let Page::Group(n) = self.page {
            Some(n)
        } else {
            None
        };
        if self.menu.save_failed {
            section(
                ui,
                c,
                crate::tr!("未能保存开始菜单设置", "Could not save preferences"),
                "",
                down,
                36.,
            );
        }
        for stage in 0..3 {
            let mut indices: &[usize] = &[];
            let mut pin_count = pinned.len();
            let mut recommendations = vec![];
            match stage {
                0 if home => {
                    let compact = self.menu.prefs.compact;
                    if section(
                        ui,
                        c,
                        crate::tr!("已固定", "Pinned"),
                        if compact {
                            crate::tr!("显示更多信息", "Show more")
                        } else {
                            crate::tr!("显示简略信息", "Show less")
                        },
                        if compact { down } else { up },
                        72.,
                    ) {
                        self.menu.prefs.compact = !compact;
                        self.menu.save();
                    }
                    if compact {
                        pin_count = pin_count.min(cols);
                    }
                    if pin_count == 0 {
                        section(
                            ui,
                            c,
                            crate::tr!("右键应用可固定到这里", "Right-click an app to pin it"),
                            "",
                            down,
                            46.,
                        );
                    }
                }
                1 if home || more => {
                    if section(
                        ui,
                        c,
                        crate::tr!("推荐的项目", "Recommended"),
                        if more {
                            crate::tr!("返回", "Back")
                        } else {
                            crate::tr!("全部显示", "Show all")
                        },
                        if more { vec2(-1., 0.) } else { vec2(1., 0.) },
                        72.,
                    ) {
                        self.visit(if more { Page::Home } else { Page::More });
                    }
                    recommendations = self.recommended(pinned);
                    if home {
                        recommendations.truncate(6);
                    }
                    if recommendations.is_empty() {
                        section(
                            ui,
                            c,
                            crate::tr!("暂无记录", "No recent items"),
                            "",
                            down,
                            48.,
                        );
                    }
                }
                2 if home => {
                    let alpha = self.menu.prefs.alphabetic;
                    if section(
                        ui,
                        c,
                        crate::tr!("全部", "All"),
                        if alpha {
                            crate::tr!("视图: 名称", "View: Name")
                        } else {
                            crate::tr!("视图: 类别", "View: Category")
                        },
                        down,
                        66.,
                    ) {
                        self.menu.prefs.alphabetic = !alpha;
                        self.menu.save();
                    }
                    if !self.menu.prefs.alphabetic {
                        groups = true;
                        break;
                    }
                    indices = &library.all;
                }
                2 if group.is_some() => {
                    let index = group.unwrap();
                    if section(
                        ui,
                        c,
                        category_name(index),
                        crate::tr!("返回", "Back"),
                        vec2(-1., 0.),
                        72.,
                    ) {
                        self.visit(Page::Home);
                    }
                    indices = &library.groups[index];
                }
                _ => continue,
            }
            let reco = stage == 1;
            let n = if reco {
                recommendations.len()
            } else if stage == 0 {
                pin_count
            } else {
                indices.len()
            };
            let columns = if reco {
                (ui.available_width() / 210.).floor().clamp(1., 3.) as usize
            } else {
                cols
            };
            let pitch = if reco { 56. } else { 84. };
            let pad = if reco {
                (ui.available_width() * 0.073).min(60.)
            } else {
                (ui.available_width() * 0.034).min(28.)
            };
            let grid = ui
                .allocate_space(vec2(
                    ui.available_width(),
                    n.div_ceil(columns) as f32 * pitch,
                ))
                .1
                .shrink2(vec2(pad, 0.));
            let w = if reco {
                (grid.width() + pad - 12.) / columns as f32
            } else {
                grid.width() / columns as f32
            };
            for j in 0..n {
                let index = offset + j;
                let x = grid.left() + (j % columns) as f32 * w;
                let y = grid.top() + (j / columns) as f32 * pitch;
                let r = area(x, y, w, pitch);
                let current = index == self.selection;
                if current && delta != 0 {
                    ui.scroll_to_rect(r, None);
                }
                if !current && !ui.is_rect_visible(r) {
                    continue;
                }
                let (item, sub) = if reco {
                    recommendations[j].clone()
                } else {
                    let app = if stage == 0 {
                        &pinned[j]
                    } else {
                        self.indexed(pins, indices[j])
                    };
                    (Item::App(app.clone()), "")
                };
                if current {
                    focus = Some(item.clone());
                }
                if !ui.is_rect_visible(r) {
                    continue;
                }
                let b = if reco {
                    r.shrink2(vec2(2., 1.)).translate(vec2(-8., 0.))
                } else {
                    r.shrink(2.)
                };
                let res = hit(ui, b, ("start-item", index));
                if res.hovered() || current && self.menu.keyboard {
                    ui.painter().rect_filled(b, 7., c.hover);
                }
                if res.clicked() {
                    selected = Some(item.clone());
                }
                if res.secondary_clicked() {
                    context = Some(item.clone());
                }
                if reco {
                    let icon = square(r.left_center() + vec2(16., 0.), 32.);
                    item_icon(ui, &mut self.menu.recommendations, &item, icon, c);
                    let ty = r.center().y;
                    left(
                        ui,
                        area(x + 44., ty - 16., w - 63., 16.),
                        item.title(),
                        12.,
                        c.ink,
                        false,
                    );
                    left(ui, area(x + 44., ty, w - 63., 16.), sub, 12., c.sub, false);
                } else {
                    let icon = square(pos2(r.center().x, y + 20.), 32.);
                    let cache = if stage == 0 {
                        &mut self.icons
                    } else {
                        &mut self.menu.tiles
                    };
                    item_icon(ui, cache, &item, icon, c);
                    let text = area(x + 3., y + 39., w - 6., 34.);
                    let mut job = crate::paint::island_text(
                        item.title(),
                        12.,
                        c.ink,
                        crate::theme::W::Regular,
                    );
                    job.wrap = egui::text::TextWrapping::truncate_at_width(text.width() - 2.);
                    job.wrap.max_rows = 2;
                    job.wrap.break_anywhere = false;
                    job.halign = Align::Center;
                    let g = ui.painter().layout_job(job);
                    let center = pos2(text.center().x, text.top() + 8.5 * g.rows.len() as f32);
                    ui.painter()
                        .galley(center - g.mesh_bounds.center().to_vec2(), g, c.ink);
                }
                res.on_hover_text(item.title());
            }
            offset += n;
        }
        self.selection = self.selection.min(offset.saturating_sub(1));
        if groups {
            let (pick, secondary) = self.category_tiles(ui, pins, &library.groups, c);
            if pick.is_some() {
                selected = pick;
            }
            if secondary.is_some() {
                context = secondary;
            }
        }
        if options || context.is_some() {
            self.options(context.or(focus), pins);
            return None;
        }
        if enter {
            return focus;
        }
        selected
    }
    fn indexed<'a>(&'a self, pins: &'a [Shortcut], i: usize) -> &'a Shortcut {
        if i < pins.len() {
            &pins[i]
        } else {
            &self.apps[i - pins.len()]
        }
    }
    fn category_tiles(
        &mut self,
        ui: &mut Ui,
        pins: &[Shortcut],
        buckets: &[Vec<usize>; 6],
        c: Colors,
    ) -> (Option<Item>, Option<Item>) {
        let mut picked = None;
        let mut options = None;
        let cols = (ui.available_width() / 183.).floor().clamp(1., 4.) as usize;
        let gap = (ui.available_width() * 0.035).min(28.);
        let pad = (ui.available_width() * 0.073).min(60.);
        let count = buckets.iter().filter(|v| !v.is_empty()).count();
        let side = ((ui.available_width() - 2. * pad + gap) / cols as f32 - gap).min(170.);
        let grid = ui
            .allocate_space(vec2(
                ui.available_width(),
                count.div_ceil(cols) as f32 * (side + 40.) + 16.,
            ))
            .1;
        let mut order = [0, 1, 2, 3, 4, 5];
        order.sort_by_key(|&k| std::cmp::Reverse(buckets[k].len()));
        for (j, k) in order.into_iter().take(count).enumerate() {
            let apps = &buckets[k];
            let tile = area(
                grid.left() + pad + (j % cols) as f32 * (side + gap),
                grid.top() + (j / cols) as f32 * (side + 40.),
                side,
                side,
            );
            let full = area(tile.left(), tile.top(), side, side + 28.);
            if !ui.is_rect_visible(full) {
                continue;
            }
            let hovered = ui.rect_contains_pointer(tile);
            ui.painter()
                .rect_filled(tile, 8., if hovered { c.active } else { c.hover });
            ui.painter().rect_stroke(
                tile,
                8.,
                (1., Color32::from_black_alpha(36)),
                egui::StrokeKind::Inside,
            );
            let title = area(tile.left(), tile.bottom(), side, 28.);
            label(
                ui,
                title,
                category_name(k),
                12.,
                c.ink,
                false,
                Align::Center,
                1,
            );
            if hit(ui, title, ("group-title", k)).clicked() {
                self.visit(Page::Group(k));
            }
            // Sparse categories use a balanced single row. The whole tile
            // remains clickable, with the same hit areas as the painted icons.
            let slots = if apps.len() <= 3 { apps.len() } else { 4 };
            for slot in 0..slots {
                let r = if slots < 4 {
                    let w = side / slots as f32;
                    area(tile.left() + slot as f32 * w, tile.top(), w, side)
                } else {
                    area(
                        tile.left() + (slot % 2) as f32 * side / 2.,
                        tile.top() + (slot / 2) as f32 * side / 2.,
                        side / 2.,
                        side / 2.,
                    )
                };
                let m = r.center() + (tile.center() - r.center()) * 0.12;
                let res = hit(ui, r, ("group", k, slot));
                if slot < 3 {
                    let item = Item::App(self.indexed(pins, apps[slot]).clone());
                    item_icon(ui, &mut self.menu.tiles, &item, square(m, 32.), c);
                    if res.clicked() {
                        picked = Some(item.clone());
                    }
                    if res.secondary_clicked() {
                        options = Some(item.clone());
                    }
                    res.on_hover_text(item.title());
                } else {
                    {
                        for (n, a) in apps.iter().skip(3).take(4).enumerate() {
                            let p =
                                m + vec2((n % 2) as f32 * 17. - 8.5, (n / 2) as f32 * 17. - 8.5);
                            let item = Item::App(self.indexed(pins, *a).clone());
                            item_icon(ui, &mut self.menu.tiles, &item, square(p, 15.), c);
                        }
                    }
                    if res.on_hover_text(category_name(k)).clicked() {
                        self.visit(Page::Group(k));
                    }
                }
            }
        }
        (picked, options)
    }
}
