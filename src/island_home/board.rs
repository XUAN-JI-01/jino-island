//! Editable overview. Coordinates are in island points, independent of display DPI.
use super::*;
use crate::app::Env;
use egui::{pos2, vec2, Color32, Rect};

pub(super) type Tile = [u16; 5]; // kind, x, y, width, height
pub(super) type Board = Vec<Tile>;
pub(super) const LABELS: [&str; 26] = [
    "Wi-Fi",
    "蓝牙",
    "亮度",
    "音量",
    "时钟与 Jino",
    "处理器",
    "内存占用",
    "日历",
    "存储",
    "设备",
    "天气",
    "专注",
    "音乐",
    "待办",
    "健康",
    "AI 额度组合",
    "工资",
    "Codex","WorkBuddy","即梦","显卡","内存","网络速度","磁盘读写","设备电量","屏幕时间",
];
pub(super) const EXTRAS: [usize; 6] = [
    crate::app::FOCUS_PAGE,
    crate::app::MUSIC_PAGE,
    crate::app::TODO_PAGE,
    crate::app::WATER_PAGE,
    crate::app::QUOTA_PAGE,
    crate::app::PAYROLL_PAGE,
];
pub(super) const BASE: [Tile; 26] = [
    [0, 17, 39, 89, 22],
    [1, 17, 62, 89, 22],
    [2, 17, 85, 89, 19],
    [3, 17, 105, 89, 19],
    [4, 112, 35, 107, 37],
    [5, 112, 78, 107, 49],
    [6, 17, 133, 202, 35],
    [7, 225, 35, 177, 76],
    [8, 225, 117, 114, 51],
    [9, 345, 117, 57, 51],
    [10, 17, 35, 267, 112],
    [11, 17, 35, 124, 46],
    [12, 17, 35, 145, 53],
    [13, 17, 35, 138, 49],
    [14, 17, 35, 122, 50],
    [15, 17, 35, 148, 52],
    [16, 17, 35, 128, 49],
    [17, 17, 35, 116, 48],
    [18, 17, 35, 116, 48],
    [19, 17, 35, 116, 48],
    [20, 17, 35, 116, 48],
    [21, 17, 35, 116, 48],
    [22, 17, 35, 151, 48],
    [23, 17, 35, 151, 48],
    [24, 17, 35, 151, 48],
    [25, 17, 35, 116, 48],
];
const LEFT: u16 = 16;
const TOP: u16 = 34;
const RIGHT: u16 = 403;
const BOTTOM: u16 = 169;
pub(super) fn rect([_, x, y, w, h]: Tile) -> Rect {
    Rect::from_min_size(pos2(x as f32, y as f32), vec2(w as f32, h as f32))
}
// One set of edges for the live surface and the editor. The three upper
// columns end on the same baseline, as do the three lower instruments.
const OLD_DEFAULT:[Tile;10]=[
    [4,17,35,108,37],[5,17,75,108,48],[7,130,38,177,76],[0,313,35,89,22],
    [1,313,58,89,22],[2,313,81,89,19],[3,313,101,89,19],[6,17,130,194,38],
    [8,216,124,116,45],[9,340,124,62,45],
];
pub(super) fn standard() -> Board {
    const GAP:u16=6;
    const ROW:u16=BOTTOM-44;
    const UPPER:u16=ROW-GAP-35;
    const CLOCK:u16=35;
    const CAL:u16=17+106+GAP;
    const CONTROLS:u16=CAL+175+GAP;
    const DISK:u16=17+195+GAP;
    const DEVICE:u16=DISK+113+GAP;
    let mut tiles=vec![
        [4,17,35,106,CLOCK],[5,17,35+CLOCK+GAP,106,UPPER-CLOCK-GAP],
        [7,CAL,35,175,UPPER],
    ];
    for i in 0u16..4 {
        let height=if i<2 {19}else{17};
        let y=35+i.min(2)*23+i.saturating_sub(2)*21;
        tiles.push([i,CONTROLS,y,402-CONTROLS,height]);
    }
    tiles.extend([[6,17,ROW,195,44],[8,DISK,ROW,113,44],[9,DEVICE,ROW,402-DEVICE,44]]);
    tiles
}

fn minsize(id: usize) -> (u16, u16) {
    match id {
        0 | 1 => (81, 19),
        2 | 3 => (77, 17),
        4 => (88, 31),
        5 => (89, 42),
        6 => (150, 28),
        7 => (151, 66),
        8 => (95, 44),
        9 => (49, 43),
        10 => (196, 84),
        _ => (105, 41),
    }
}
fn valid(a: &[Tile]) -> bool {
    a.len() <= BASE.len()
        && a.iter().enumerate().all(|(i, &t)| {
            let [id, x, y, w, h] = t;
            let (mw, mh) = minsize(id as usize);
            (id as usize) < BASE.len()
                && x >= LEFT
                && y >= TOP
                && w >= mw
                && h >= mh
                && x.saturating_add(w) <= RIGHT
                && y.saturating_add(h) <= BOTTOM
                && a[..i].iter().all(|&u| u[0] != id && !overlap(t, u))
        })
}
fn overlap([_, x, y, w, h]: Tile, [_, a, b, c, d]: Tile) -> bool {
    x < a + c && a < x + w && y < b + d && b < y + h
}
fn nearest(t: Tile, placed: &[Tile]) -> Option<Tile> {
    let [id, x, y, w, h] = t;
    let mut xs = vec![LEFT, RIGHT - w, x.clamp(LEFT, RIGHT - w)];
    let mut ys = vec![TOP, BOTTOM - h, y.clamp(TOP, BOTTOM - h)];
    for &[_, a, b, c, d] in placed {
        xs.extend([
            a,
            a + c + 2,
            a.saturating_sub(w + 2),
            (a + c).saturating_sub(w),
        ]);
        ys.extend([
            b,
            b + d + 1,
            b.saturating_sub(h + 1),
            (b + d).saturating_sub(h),
        ]);
    }
    let mut dist = u32::MAX;
    let mut best = None;
    for &a in &xs {
        if a < LEFT || a + w > RIGHT {
            continue;
        }
        for &b in &ys {
            if b < TOP || b + h > BOTTOM {
                continue;
            }
            let score = (a.abs_diff(x) as u32).pow(2) + (b.abs_diff(y) as u32).pow(2);
            let p = [id, a, b, w, h];
            if score < dist && !placed.iter().any(|&s| overlap(p, s)) {
                best = Some(p);
                dist = score
            }
        }
    }
    best
}
// Reserve the dropped rectangle, move only intersecting tiles first. If the
// surrounding space is fragmented, pack larger tiles before the small switches.
fn arrange(tiles: &[Tile], target: Tile, compact: bool) -> Option<Board> {
    let rest: Board = tiles
        .iter()
        .copied()
        .filter(|t| t[0] != target[0])
        .collect();
    let mut out = vec![target];
    let mut moved = Vec::new();
    for &t in &rest {
        if overlap(t, target) {
            moved.push(t)
        } else {
            out.push(t)
        }
    }
    moved.sort_by_key(|t| std::cmp::Reverse(t[3] as u32 * t[4] as u32));
    for t in moved {
        if let Some(v) = nearest(t, &out) {
            out.push(v)
        } else {
            break;
        }
    }
    if out.len() == rest.len() + 1 {
        return Some(out);
    }
    for pass in 0..if compact { 4 } else { 2 } {
        let mut rest = rest.clone();
        if pass >= 2 {
            for t in &mut rest {
                (t[3], t[4]) = minsize(t[0] as usize);
            }
        }
        if pass % 2 == 0 {
            rest.sort_by_key(|t| std::cmp::Reverse(t[4]))
        } else {
            rest.sort_by_key(|t| std::cmp::Reverse(t[3] as u32 * t[4] as u32))
        }
        out = vec![target];
        for mut t in rest {
            t[1] = LEFT;
            t[2] = TOP;
            out.push(match nearest(t, &out) {
                Some(r) => r,
                None => break,
            });
        }
        if out.len() == tiles.iter().filter(|t| t[0] != target[0]).count() + 1 {
            return Some(out);
        }
    }
    None
}
pub(super) fn insert(board: &[Tile], id: usize) -> Option<Board> {
    let base = BASE[id];
    let (w, h) = minsize(id);
    for t in [base, [base[0], LEFT, TOP, w, h]] {
        if let Some(slot) = nearest(t, board) {
            let mut a = board.to_vec();
            a.push(slot);
            return Some(a);
        }
        for (x, y) in [
            (LEFT, TOP),
            (RIGHT - t[3], TOP),
            (LEFT, BOTTOM - t[4]),
            (RIGHT - t[3], BOTTOM - t[4]),
        ] {
            if let Some(b) = arrange(board, [t[0], x, y, t[3], t[4]], true) {
                return Some(b);
            }
        }
    }
    None
}
fn adjusted(tile: Tile, delta: egui::Vec2, resize: bool, all: &[Tile]) -> Tile {
    let [id, x, y, w, h] = tile;
    let clamp = |v: u16, d: f32, l: u16, r: u16| ((v as f32 + d).round() as u16).clamp(l, r);
    if resize {
        let (mw, mh) = minsize(id as usize);
        let s = ((w as f32 + delta.x) / w as f32).max((h as f32 + delta.y) / h as f32);
        let scale = if delta.x.abs() > delta.y.abs() {
            1. + delta.x / w as f32
        } else if delta.y.abs() > 1. {
            1. + delta.y / h as f32
        } else {
            s
        };
        let scale = scale
            .min((RIGHT - x) as f32 / w as f32)
            .min((BOTTOM - y) as f32 / h as f32);
        return [
            id,
            x,
            y,
            clamp(w, w as f32 * (scale - 1.), mw, RIGHT - x),
            clamp(h, h as f32 * (scale - 1.), mh, BOTTOM - y),
        ];
    }
    let mut xx = clamp(x, delta.x, LEFT, RIGHT - w);
    let mut yy = clamp(y, delta.y, TOP, BOTTOM - h);
    let mut dx = 4;
    let mut dy = 4;
    for &[k, a, b, c, d] in all {
        if k == id {
            continue;
        }
        for v in [
            a,
            a + c + 2,
            (a + c).saturating_sub(w),
            a.saturating_sub(w + 2),
        ] {
            if v >= LEFT && v + w <= RIGHT && v.abs_diff(xx) < dx {
                dx = v.abs_diff(xx);
                xx = v
            }
        }
        for v in [
            b,
            b + d + 1,
            (b + d).saturating_sub(h),
            b.saturating_sub(h + 1),
        ] {
            if v >= TOP && v + h <= BOTTOM && v.abs_diff(yy) < dy {
                dy = v.abs_diff(yy);
                yy = v
            }
        }
    }
    [id, xx, yy, w, h]
}
#[derive(Default)]
pub(super) struct Editor {
    pub pending: Option<Board>,
    pub selected: Option<usize>,
    pub dragging: Option<(Tile, bool, egui::Pos2)>,
    pub undo: Vec<Board>,
    pub error: bool,
    pub library: bool,
    pub picker_more:bool,
}
impl Editor {
    pub fn replace(&mut self, old: &[Tile], next: Option<Board>) {
        self.error = next.is_none();
        if let Some(new) = next {
            if old == new {
                return;
            }
            if self.undo.len() >= 16 {
                self.undo.remove(0);
            }
            self.undo.push(old.to_vec());
            self.pending = Some(new);
        }
    }
    pub(super) fn toggle(&mut self, current: &[Tile], id: usize) {
        let mut copy = current.to_vec();
        if let Some(at) = copy.iter().position(|t| t[0] as usize == id) {
            copy.remove(at);
            self.selected = None;
            self.replace(current, Some(copy));
        } else {
            self.replace(current, insert(current, id));
            if !self.error {
                self.selected = Some(id)
            }
        }
    }
}
impl App {
    pub(super) fn overview_tiles(&self) -> Board {
        self.dabai
            .home
            .board
            .pending
            .as_ref()
            .or(self.settings.dabai.atmosphere.board.as_ref())
            .filter(|b| valid(b) && b.as_slice()!=OLD_DEFAULT)
            .cloned()
            .unwrap_or_else(standard)
    }
    pub(super) fn overview_board(&mut self, c: &Card, env: &Env, cmds: &mut Vec<Cmd>, edit: bool) {
        let tiles = if edit {
            self.overview_tiles()
        } else {
            self.settings
                .dabai
                .atmosphere
                .board
                .clone()
                .filter(|a| valid(a) && a.as_slice()!=OLD_DEFAULT)
                .unwrap_or_else(standard)
        };
        if tiles.is_empty() {
            c.centered_text(
                209.5,
                94.,
                "从组件库添加常用功能",
                13.,
                W::Semibold,
                theme::GRAY,
                H::Center,
            );
        }
        // Keep the desktop and editable preview on the same coordinate system.
        let sel = self.dabai.home.board.selected;
        let drag = self.dabai.home.board.dragging;
        let pos = c.ui.ctx().pointer_interact_pos().map(|p| c.to_local(p));
        let mut next = None;
        for &t in &tiles {
            let i = t[0] as usize;
            let b = rect(t);
            let [_, _, _, w, h] = BASE[i];
            let s = (b.width() / w as f32).min(b.height() / h as f32);
            let off = b.center() - rect(BASE[i]).center().to_vec2() * s;
            let clip = c.clipped(b.min.x, b.min.y, b.width(), b.height());
            let view = clip.shifted(off.x, off.y).scaled(0., 0., s);
            let ink = if i == 6 {
                Color32::from_rgb(113, 220, 120)
            } else if i == 7 {
                Color32::from_rgb(255, 121, 114)
            } else {
                theme::CYAN
            };
            let hot=c.live && c.ui.rect_contains_pointer(c.rect(b.left(),b.top(),b.width(),b.height()));
            if i<4 {
                let on=i<2 && self.dabai.controls.radio_on(i);
                crate::control_page::control_pill(c,b.left(),b.top(),b.width(),b.height(),on,hot);
            } else {
                c.instrument(b.left(),b.top(),b.width(),b.height(),ink,edit && sel==Some(i),hot);
            }
            if edit {
                let hit = c
                    .movable_tile(b, ("overview-slot", i))
                    .on_hover_cursor(egui::CursorIcon::Grab);
                let selected = sel == Some(i);
                let grip = selected.then(|| {
                    c.hit_drag(b.max.x - 15., b.max.y - 14., 15., 14., ("slot-size", i))
                        .on_hover_cursor(egui::CursorIcon::ResizeNwSe)
                });
                if hit.clicked() {
                    self.dabai.home.board.selected = Some(i);
                }
                let resize = grip.as_ref().is_some_and(|r| r.drag_started());
                if hit.drag_started() || resize {
                    if let Some(p) = c.ui.ctx().input(|i| i.pointer.press_origin()) {
                        self.dabai.home.board.dragging = Some((t, resize, c.to_local(p)));
                        self.dabai.home.board.selected = Some(i);
                    }
                }
                if selected {
                    c.painter.rect_stroke(
                        c.rect(b.min.x, b.min.y, b.width(), b.height()),
                        7. * c.s,
                        egui::Stroke::new(1.3, ink),
                        egui::StrokeKind::Inside,
                    );
                    for d in [4., 7.] {
                        c.seg(
                            (b.max.x - d - 2., b.max.y - 2.),
                            (b.max.x - 2., b.max.y - d - 2.),
                            1.2,
                            ink,
                        );
                    }
                }
            }
            let view = if edit { view.ghost() } else { view };
            if let Some(tab) = self.paint_overview_part(&view, env, cmds, i, rect(BASE[i])) {
                next = Some(tab)
            }
        }
        if edit {
            if let Some((tile, resize, origin)) = drag {
                if let Some(pos) = pos {
                    let target = adjusted(tile, pos - origin, resize, &tiles);
                    let b = rect(target);
                    let new = arrange(&tiles, target, false);
                    let tint = if new.is_some() {
                        theme::CYAN
                    } else {
                        theme::RED_TOP
                    };
                    c.fill(
                        b.min.x,
                        b.min.y,
                        b.width(),
                        b.height(),
                        8.,
                        crate::paint::alpha(tint, 0.17),
                    );
                    c.painter.rect_stroke(
                        c.rect(b.min.x, b.min.y, b.width(), b.height()),
                        8.,
                        egui::Stroke::new(1.6, tint),
                        egui::StrokeKind::Inside,
                    );
                    c.centered_text(
                        b.center().x,
                        b.center().y,
                        label(tile[0] as usize),
                        10.,
                        W::Bold,
                        theme::WHITE,
                        H::Center,
                    );
                    if c.ui.input(|i| i.pointer.primary_released()) {
                        self.dabai.home.board.replace(&tiles, new);
                        self.dabai.home.board.dragging = None;
                    }
                }
                if !c.ui.input(|i| i.pointer.primary_down()) {
                    self.dabai.home.board.dragging = None;
                }
            }
        } else if let Some(tab) = next {
            self.choose_tab(&tab);
        }
    }
}

pub(super) fn forecast_board() -> Board {
    vec![
        [10, 17, 35, 249, 111],
        [4, 274, 36, 121, 42],
        [5, 274, 83, 116, 52],
        [3, 275, 141, 110, 23],
    ]
}
impl App {
    pub(super) fn board_settings(&mut self, ui: &mut egui::Ui) {
        let current = self.overview_tiles();
        let migrating = !self.overview_mode();
        let selected = self.dabai.home.board.selected;
        let open = self.dabai.home.board.library;
        ui.add_space(4.);
        ui.horizontal_wrapped(|ui| {
            let editor = &mut self.dabai.home.board;
            if ui
                .button(if open {
                    crate::tr!("收起组件库", "Hide widgets")
                } else {
                    crate::tr!("添加组件", "Add widgets")
                })
                .clicked()
            {
                editor.library = !open;
            }
            if ui.button(crate::tr!("天气组合", "Weather set")).clicked() {
                editor.replace(&current, Some(forecast_board()));
                editor.selected = None;
            }
            if ui.button(crate::tr!("恢复默认", "Reset")).clicked() {
                editor.replace(&current, Some(standard()));
                editor.selected = None;
            }
            if ui
                .add_enabled(
                    !editor.undo.is_empty(),
                    egui::Button::new(crate::tr!("撤销", "Undo")),
                )
                .clicked()
            {
                editor.pending = editor.undo.pop();
                editor.selected = None;
                editor.error = false;
            }
            if ui.button(crate::tr!("取消", "Cancel")).clicked() {
                *editor = Editor::default();
            }
            if ui
                .add_enabled(
                    migrating || editor.pending.is_some(),
                    egui::Button::new(
                        egui::RichText::new(crate::tr!("保存", "Save")).color(Color32::BLACK),
                    )
                    .fill(theme::CYAN),
                )
                .clicked()
            {
                self.settings.dabai.atmosphere.board = Some(editor.pending.take().unwrap_or_else(|| current.clone()));
                self.settings.dabai.atmosphere.overview = Some(true);
                ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
                self.settings.save();
                *editor = Editor::default();
            }
        });
        if migrating {
            crate::extras::settings_hint(ui, crate::tr!(
                "保存后启用新版首页，原布局数据会保留。",
                "Save to switch to this layout. Your previous layout data will be kept."
            ));
        }
        if self.dabai.home.board.error {
            ui.colored_label(
                theme::RED_TOP,
                crate::tr!(
                    "空间不足，请缩小或移除一个组件。",
                    "Make room by shrinking or removing a widget."
                ),
            );
        } else if let Some(id) = selected.filter(|&i| current.iter().any(|t| t[0] as usize == i)) {
            ui.horizontal_wrapped(|ui| {
                ui.label(label(id));
                if ui.small_button(crate::tr!("移除", "Remove")).clicked() {
                    self.dabai.home.board.toggle(&current, id);
                }
                ui.weak(crate::tr!(
                    "拖动右下角调整大小",
                    "Drag the corner to resize"
                ));
            });
        } else {
            crate::extras::settings_hint(
                ui,
                crate::tr!(
                    "拖动组件排列，选中后可调整大小。保存后应用到首页。",
                    "Drag to move, select to resize, then save to apply."
                ),
            );
        }
        if !self.dabai.home.board.library {
            return;
        }
        let now = chrono::Local::now();
        let env = Env {
            today: now.format("%Y-%m-%d").to_string(),
            clock: now.format("%H:%M").to_string(),
            ..Default::default()
        };
        let groups:[(&str,&[usize]);5]=[
            (crate::tr!("日常","Daily"),&[10,4,7,12,11,13,14,25,16]),
            (crate::tr!("控制","Controls"),&[0,1,2,3]),
            (crate::tr!("性能","Performance"),&[5,20,21,22,23,6,8]),
            (crate::tr!("设备","Devices"),&[9,24]),
            (crate::tr!("额度","Usage"),&[15,17,18,19]),
        ];
        let key=ui.id().with("library-selection");
        let mut id=ui.ctx().data(|d|d.get_temp::<usize>(key)).unwrap_or(10);
        ui.horizontal_wrapped(|ui|{
            for (title,list) in groups {
                if ui.selectable_label(list.contains(&id),title).clicked(){id=list[0];}
            }
        });
        let list=groups.iter().find(|(_,list)|list.contains(&id)).unwrap().1;
        let scale=((ui.available_width()-22.)/278.).clamp(0.3,0.82);
        // Each outline uses the same scale, including previously resized tiles.
        ui.horizontal_wrapped(|ui|{
            for &item in list {
                let member=current.iter().find(|t| t[0] as usize==item);
                let dims=rect(member.copied().unwrap_or(BASE[item])).size();
                let label=if member.is_some(){format!("{}  ✓",label(item))}else{label(item).to_string()};
                let w=(dims.x*scale+18.).max(108.);
                let (slot,response)=ui.allocate_exact_size(vec2(w,dims.y*scale+50.),egui::Sense::click());
                let selected=id==item;
                let ink=ui.visuals().text_color();
                let color=if selected{crate::settings_theme::selection(ui.ctx())}else{crate::paint::alpha(ink,if response.hovered(){0.12}else{0.05})};
                ui.painter().rect_filled(slot,10.,color);
                let ink=if selected{crate::settings_theme::selected_ink(ui.ctx())}else{ink};
                let target=Rect::from_center_size(slot.center()-vec2(0.,16.),dims*scale);
                ui.painter().rect_stroke(target,(target.height()/2.).min(8.),(1.,crate::paint::alpha(ink,0.7)),egui::StrokeKind::Inside);
                for (text,y,font) in [(label,slot.bottom()-27.,11.),(format!("{:.0} × {:.0}",dims.x,dims.y),slot.bottom()-12.,10.)]{
                    let mut job=crate::paint::island_text(&text,font,ink,W::Semibold);
                    job.wrap=egui::text::TextWrapping::truncate_at_width(w-8.);
                    let g=ui.painter().layout_job(job);
                    ui.painter().galley(pos2(slot.center().x,y)-g.mesh_bounds.center().to_vec2(),g,ink);
                }
                if response.clicked(){id=item;}
            }
        });
        ui.ctx().data_mut(|d|d.insert_temp(key,id));
        let tile=current.iter().find(|t| t[0] as usize==id).copied();
        let actual=rect(tile.unwrap_or(BASE[id]));
        let base=rect(BASE[id]);
        let fit=((ui.available_width()-16.)/actual.width()).clamp(0.2,1.);
        let (bounds,_)=ui.allocate_exact_size(vec2(ui.available_width(),(fit*actual.height()+24.).max(92.)),egui::Sense::hover());
        crate::visual::preview_stage(ui,bounds,self.new_year(),self.effective_skin()==crate::model::Skin::Liquid);
        let panel=Rect::from_center_size(bounds.center(),actual.size()*fit);
        let radius=(panel.height()*0.5).min(10.);
        ui.painter().rect_filled(panel,radius,self.preview_fill());
        let first=crate::skin_paint::shape_count(ui.ctx(),ui.layer_id());
        let preview=Card::new(ui,panel.min,bounds.intersect(ui.clip_rect())).ghost();
        if id<4 {crate::control_page::control_pill(&preview,0.,0.,panel.width(),panel.height(),id<2 && self.dabai.controls.radio_on(id),false);}
        else {preview.instrument(0.,0.,panel.width(),panel.height(),theme::CYAN,false,false);}
        let scale=(panel.width()/base.width()).min(panel.height()/base.height());
        let origin=panel.center()-base.center().to_vec2()*scale;
        let face=Card::new(ui,origin,panel.intersect(ui.clip_rect())).scaled(0.,0.,scale).ghost();
        self.paint_overview_part(&face,&env,&mut Vec::new(),id,base);
        self.finish_home_preview(ui,first);
        ui.horizontal_wrapped(|ui|{
            ui.strong(label(id));
            ui.label(format!("{:.0} × {:.0}   ·   {:.0}%",actual.width(),actual.height(),fit*100.));
            if ui.button(if tile.is_some(){crate::tr!("移除","Remove")}else{crate::tr!("添加到主页","Add to Home")}).clicked(){
                self.dabai.home.board.toggle(&current,id);
            }
        });
    }
    pub(super) fn board_picker(&mut self, c: &Card) {
        let tiles = self.overview_tiles();
        let start=if self.dabai.home.board.picker_more {15}else{0};
        for id in start..(start+15).min(BASE.len()) {
            let x = 17. + 78. * ((id-start) % 5) as f32;
            let y = 36. + 33. * ((id-start) / 5) as f32;
            let added = tiles.iter().any(|t| t[0] as usize == id);
            let hit = c
                .hit(x, y, 73., 27., ("pick-board", id))
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let ink = if added { theme::CYAN } else { theme::WHITE };
            c.fill(
                x,
                y,
                73.,
                27.,
                9.,
                crate::paint::alpha(ink, if hit.hovered() { 0.21 } else { 0.10 }),
            );
            c.centered_text(
                x + 7.,
                y + 13.5,
                &c.fit(label(id), 10.5, W::Semibold, 49.),
                10.5,
                W::Semibold,
                ink,
                H::Left,
            );
            c.seg((x + 58., y + 13.5), (x + 66., y + 13.5), 1.4, ink);
            if !added {
                c.seg((x + 62., y + 9.5), (x + 62., y + 17.5), 1.4, ink);
            }
            if hit.clicked() {
                self.dabai.home.board.toggle(&tiles, id);
            }
        }
        let more=&mut self.dabai.home.board.picker_more;
        c.centered_text(61.,147.,if *more{crate::tr!("‹ 上一组","‹ Back")}else{crate::tr!("更多组件 ›","More ›")},11.,W::Semibold,theme::CYAN,H::Center);
        if c.hit(20.,135.,88.,23.,"more-tiles").clicked(){*more=!*more;}
        if self.dabai.home.board.error {
            c.centered_text(
                292.,
                148.,
                crate::tr!("空间不足，先移除一个组件", "Remove a widget first"),
                10.,
                W::Semibold,
                theme::RED_TOP,
                H::Center,
            );
        }
    }
}
fn label(id: usize) -> &'static str {
    if crate::locale::is_english() {
        [
            "Wi-Fi",
            "Bluetooth",
            "Brightness",
            "Volume",
            "Clock & Jino",
            "Processor",
            "Memory usage",
            "Calendar",
            "Storage",
            "Devices",
            "Weather",
            "Focus",
            "Music",
            "Tasks",
            "Health",
            "AI usage",
            "Pay",
            "Codex","WorkBuddy","Dreamina","GPU","RAM","Network","Disk I/O","Device power","Screen time",
        ][id]
    } else {
        LABELS[id]
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn home_panel_edges_follow_the_same_grid_at_every_dpi(){
        for scale in [1.,1.25,1.5,2.] {
            let grid=standard();
            let r=|i:u16|rect(*grid.iter().find(|tile|tile[0]==i).unwrap());
            let same=|a:f32,b:f32|assert!(((a*scale).round()-(b*scale).round()).abs()<=1.);
            for i in [0,4] {same(r(i).top(),r(7).top());}
            for i in [3,5] {same(r(i).bottom(),r(7).bottom());}
            for i in [8,9] {same(r(i).top(),r(6).top());same(r(i).bottom(),r(6).bottom());}
            same(r(6).left(),r(4).left());same(r(9).right(),r(0).right());
            for (a,b) in [(4,7),(7,0),(6,8),(8,9)] {same(r(b).left()-r(a).right(),6.);}
            for i in 0..3 {same(r(i+1).top()-r(i).bottom(),4.);}
        }
    }
    #[test]
    fn board_127_valid_and_bounded() {
        assert!(valid(&standard()) && valid(&forecast_board()));
        assert!(!valid(&[[0, 16, 35, 85, 22], [1, 30, 37, 85, 22]]));
        assert!(!valid(&[[0, 16, 35, u16::MAX, 22]]));
        for tile in standard() {
            for delta in [vec2(-450., -110.), vec2(999., 999.), vec2(54., -21.)] {
                for resize in [true, false] {
                    let target = adjusted(tile, delta, resize, &standard());
                    if let Some(b) = arrange(&standard(), target, false) {
                        assert!(valid(&b));
                        assert_eq!(b.len(), 10);
                    }
                }
            }
        }
        for i in 10..BASE.len() {
            let res = insert(&standard(), i);
            if let Some(b) = res {
                assert!(valid(&b));
                assert_eq!(b.len(), 11);
            }
        }
        let mut editor = Editor::default();
        editor.toggle(&standard(), 7);
        assert_eq!(editor.pending.as_ref().unwrap().len(), 9);
        assert_eq!(editor.undo.pop().unwrap(), standard());
    }
}
