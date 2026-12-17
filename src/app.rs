//! 灵动岛主体：状态、悬停形变、切页、顶栏与公共层。与平台无关——
//! Windows 外壳（`main.rs`）和无窗口录制器（`daozai-record`）共用同一份代码。
//!
//! 时间一律来自 `Env::t`（秒），不直接读系统时钟，所以录屏可逐帧复现。

mod morph;
mod timers;
mod playback;
mod frame_prep;
mod input_routing;
mod attachments;
mod navigation_state;
mod messages;
mod edits;
pub(crate) mod feedback;
mod resident_header;
mod resident_reorder;
mod card_shell;
mod surface;
use surface::{round_rect_points,pill_shadow};
mod guides;
mod overlays;
mod account_state;
pub(crate) use account_state::{CalendarFeed,CalendarState,CalendarForm,MailState,MailForm};
mod mail_events;
mod calendar_events;
#[cfg(feature="record")] mod account_previews;
use crate::extras::{Alert, HealthReminder, PetState};
use crate::anim::{self, lerp, smoothstep, Spring};
use crate::bar_layout::{self as bar, Layout};
use crate::calendar;
use crate::glass;
use crate::lyrics;
use crate::mail;
use crate::model;
use crate::paint::{self, Card, H};
use crate::resident_date::ResidentDay;
use crate::shape;
use crate::smtc::{NowPlaying, Transport};
use crate::theme::{self, size, W};
use eframe::egui::{self, Color32, Pos2, Rect, Vec2};
use std::collections::HashMap;
use std::path::PathBuf;

// ---------- 几何（逻辑点；原版 125% 截图 ÷ 1.25） ----------
pub const PW: f32 = 419.0; // 展开面板宽
pub const PH: f32 = 140.0; // 展开面板高
const NAV_ARROW_X: f32 = 21.0;
const NAV_ARROW_HIT_RADIUS: f32 = 13.0;
const PAGE_SHORTCUT_ROW_H: f32 = 24.0;
pub const MUSIC_PAGE: usize = 0;
pub const FOCUS_PAGE: usize = 1;
pub const WATER_PAGE: usize = 2;
/// 久坐提醒的标题（通知按钮据此区分喝水提醒）。
pub const SIT_TITLE: &str = "该起来活动了";

pub const SHELF_PAGE: usize = 3;
pub const TODO_PAGE: usize = 4;
pub const MAIL_PAGE: usize = 5;
pub const QUOTA_PAGE: usize = 6;
pub const CALENDAR_PAGE: usize = 7;
pub const WEATHER_PAGE: usize = 8;
pub const PERFORMANCE_PAGE: usize = 9;
pub const BLUETOOTH_PAGE: usize = 10;
pub const PAYROLL_PAGE: usize = 11;
pub(crate) const WEATHER_H: f32 = 176.0;
pub(crate) const CALENDAR_H: f32 = 216.0;
pub const BAR_W: f32 = 163.0; // 收起药丸宽
pub const BAR_H: f32 = 30.0; // 收起药丸高
pub(crate) const HUD_W: f32 = 166.0;
const LYRIC_LEADING: f32 = 50.0; // 点阵耳机与间距
const LYRIC_TRAILING: f32 = 24.0; // 播放波形与间距

// Measure and paint the same slot. A standalone lyric pill owns its portrait,
// while a full bar already has one, even when other items separate it from music.
fn lyric_leading(row: &Layout) -> f32 {
    if row.x[bar::PET].is_some() { 0. } else { LYRIC_LEADING }
}

pub(crate) const HUD_TRACK_X: f32 = 14.0;
pub(crate) const HUD_TRACK_W: f32 = 98.0;
pub const BAR_W_MIN: f32 = 56.0; // 极简小条
pub const BAR_H_MIN: f32 = 9.0;
pub const FLARE: f32 = 17.6; // 顶部外翻肩宽
pub const FLARE_H: f32 = 16.0; // 外翻收敛高度
pub const RAD: f32 = 33.0; // 底部圆角
pub const WIN_W: f32 = 640.0; // 窗口（透明画布）
const RESIDENT_MARGIN: f32 = 16.0;
const MAX_RESIDENT_ROW: f32 = WIN_W - 2.0 * RESIDENT_MARGIN;
pub const CANVAS_W: f32 = WIN_W + 320.0; // 保留右侧通知及阴影的完整空间，原岛仍按 WIN_W 定位。
pub const WIN_H: f32 = 378.0 + PAGE_SHORTCUT_ROW_H; // 性能页展开 360 高，再留出投影
/// 胶囊皮肤与屏幕顶边的间隙。
pub const PILL_GAP: f32 = 6.0;


pub(crate) const PAGE_NAMES: [&str; 12] = ["音乐", "专注", "健康", "中转站", "待办", "邮箱", "AI 额度", "日程", "天气", "系统性能", "无线设备", "实时工资"];
const PAGE_NAMES_ENGLISH: [&str; PAGE_NAMES.len()] = ["Music", "Focus", "Health", "Shelf", "Tasks", "Mail", "AI Usage", "Calendar", "Weather", "Performance", "Wireless", "Live Pay"];
pub(crate) const PAGE_SHORTCUT_KEYS: [&str; PAGE_NAMES.len()] = [
    "music", "focus", "health", "shelf", "tasks", "mail", "quota", "calendar", "weather",
    "performance", "wireless", "payroll",
];
pub(crate) const PAGE_SETTINGS_TABS: [usize; PAGE_NAMES.len()] = [1,2,3,5,4,7,11,8,12,15,crate::extras::SETTINGS_TAB_WIRELESS,20];

// ---------- 动效参数 ----------
/// 非常驻控件自身的悬停缓冲；常驻胶囊使用用户设置的停留时间。
const AUXILIARY_HOVER_DELAY: f64 = 0.20;
const HOVER_SLOP: f32 = 6.0;
/// A brush against the screen edge should not uncover the resident capsule.
const STRIP_CONTACT: f64 = 0.075;

#[derive(Clone, Copy)]
enum StripWake {
    Contact(f64),
    Restoring,
    Resident,
}
/// 移开后等待多久开始收起；这段时间内回来不会收。
const LEAVE_DELAY: f64 = 0.12;
const PAGE_EDGE_OVERLAP: f32 = 8.0;
const SWELL: (f32, f32) = (1.075, 1.13);
// 展开：欠阻尼，末段约 5% 过冲后回落；高度略软于宽度，像「垂落」下来。
const OPEN_W: (f32, f32) = (426.0, 0.74);
const OPEN_H: (f32, f32) = (396.0, 0.77);
// 收起：临界阻尼，约 0.18 s 干净收回，无回弹。
const CLOSE: (f32, f32) = (620.0, 1.0);
const SWELL_K: (f32, f32) = (420.0, 0.8);
const PAGE_SLIDE: f32 = 32.0;
const PAGE_TURN_DURATION: f32 = 0.34;

pub struct Options {
    /// 是否联网查歌词（录制/测试时关掉）。
    pub fetch_lyrics: bool,
    /// 吉祥物在多久无操作后出现（秒）。
    pub pet_idle: f64,
}

impl Default for Options {
    fn default() -> Self {
        Self { fetch_lyrics: true, pet_idle: 45.0 }
    }
}

/// 每帧由外壳提供的外部世界。
#[derive(Clone, Default)]
pub struct Env {
    pub t: f64,
    /// `HH:MM:SS`
    pub clock: String,
    /// `YYYY-MM-DD`
    pub today: String,
    /// 顶栏日期，例如 `10月28日 周三`
    pub date: String,
    pub battery: Option<u8>,
    pub charging: bool,
    /// 互联网连接状态；未知时不触发表情提醒。
    pub network: Option<bool>,
    /// 光标位置（与 `frame` 传入的 `win` 同一坐标系）；不在窗口附近时为 None。
    pub cursor: Option<Pos2>,
    /// Windows 虚拟桌面中的鼠标物理坐标，跨屏时独立于岛体窗口。
    pub desktop_cursor: Option<(i32,i32)>,
    pub cancel_position_drag: bool,
    /// 窗口移开后也能在原生桌面上识别松手。
    pub primary_down: Option<bool>,
    pub resident_alt_down: bool,
    pub pass_input: bool,
    pub quick_open: bool,
    pub idle_seconds: Option<f64>,
    /// 当前会话是否处于锁屏（Win + L、自动锁屏、唤醒后的登录界面）。
    pub screen_locked: bool,
    /// 正在生成Jino的小岛演示录屏。
    pub recording: bool,
    /// 因「全屏时隐藏」而隐藏岛体，沿用外壳对设置和所在屏幕的判断。
    pub fullscreen_hidden: bool,
    /// 前台浏览器的顶部是否与岛重叠；Jino的小岛自身窗口或暂不可读时为 None。
    pub browser_at_top: Option<bool>,
    pub media: NowPlaying,
    /// 系统主音量（0..100, 是否静音）；v0.5.4 音量条与系统双向同步。
    pub volume: Option<(u32, bool)>,
    /// 蓝牙设备快照：连接状态、电量来源及本次会话的断开记录。
    pub bt: Vec<crate::bt::Device>,
    /// 蓝牙服务是否已经完成首次扫描。
    pub bt_ready: bool,
    pub receivers_ready: bool,
    /// Windows 当前识别到的 2.4G USB 接收器。
    pub receivers: Vec<crate::bt::Device>,
    /// 岛所在屏幕（与 `win` 同一坐标系，逻辑点）；用于让通知详情留在屏幕内。
    pub screen: Option<Rect>,
    /// 毛玻璃皮肤：岛体四周采样得到的背景色（sRGB 0..1）。
    pub backdrop: Option<[f32; 3]>,
    /// 毛玻璃皮肤：系统背景模糊当前是否生效。
    pub glass_blur: bool,
    /// 不支持逐像素透明的兼容后端需要按内容轮廓裁剪窗口。
    pub opaque_surface: bool,
    #[cfg(all(windows, feature = "sdk-material"))]
    pub material_active: bool,
    #[cfg(all(windows, feature = "sdk-material"))]
    pub material_appearance: crate::material::Appearance,
}

impl Env {
    pub fn hour(&self) -> usize {
        self.clock.get(0..2).and_then(|s| s.parse().ok()).unwrap_or(12)
    }
    pub fn minute(&self) -> u32 {
        self.clock.get(3..5).and_then(|s| s.parse().ok()).unwrap_or(0)
    }
}

pub use crate::messenger::{Messenger,Unread};

/// 展开后未读胶囊的宽度、离面板的间距和每个图标占的高度。
pub(crate) const UNREAD_W: f32 = 40.0;
pub(crate) const UNREAD_GAP: f32 = 8.0;
pub(crate) const UNREAD_SLOT: f32 = 36.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationSound { Silent, System, Health }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShiftOccasion { Lunch, OffWork, Water, Stand, FocusComplete, BreakComplete }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SceneOptions {
    pub style: u8,
    pub wages: Option<std::sync::Arc<crate::payroll::SceneWages>>,
}

/// 交给外壳执行的副作用。
#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    ShowShiftScene { occasion: ShiftOccasion, reduced_motion: bool, options: SceneOptions },
    Media(Transport),
    OpenMusicPlayer(String),
    Open(PathBuf),
    ViewMessenger(Unread),
    OpenUrl(String),
    /// 需要键盘输入：外壳应让窗口可激活并取得焦点。
    Focus,
    Reveal(PathBuf),
    Copy(String),
    Notify(String, String, NotificationSound),
    RequestNotifications,
    RequestQqNotifications,
    DisconnectNotifications,
    ToggleAutostart,
    AddFiles,
    DragFile(PathBuf),
    QuotaRefresh,
    QuotaConnected,
    WorkBuddyBindingChanged(String),
    QuotaChooseFile,
    QuotaChooseProfile,
    /// 把系统主音量设为 0..100（v0.5.4 音量条）。
    SetVolume(u32),
    /// 切换系统静音。
    ToggleMute,
    /// 音量命令携带点击时的播放器身份，避免切换歌曲来源后误调其他应用。
    MusicVolume(Transport,String),
    /// v0.5.5：账号清单变了，让外壳重新同步收信线程。
    MailSync,
    /// 测试某个邮箱的连接（授权码只在内存里传给工作线程）。
    MailTest(mail::Account, String),
    MailManage(crate::mail_manage::Request),
    /// v0.5.6：用临时密码试连日历，成功后才允许落盘。
    CalendarTest(calendar::Config, String),
    /// 让外壳立即同步一次日历。
    CalendarSync,
    CalendarMonth(chrono::NaiveDate),
    /// 断开并删除日历配置（凭据由界面删除）。
    CalendarForget,
    /// 选择 .ics 文件导入本机日程。
    CalendarImport,
    /// 重启Jino的小岛（切换渲染方式后生效）。
    RestartApp,
}

/// 毛玻璃皮肤下原生窗口区域的组成部分（相对 `win` 左上角，逻辑点）。
/// 系统模糊只出现在窗口区域内，所以区域要贴合岛体轮廓，而不是外接矩形。
#[derive(Clone, Debug, PartialEq)]
pub enum GlassShape {
    /// 任意闭合轮廓。
    Outline(Vec<Pos2>),
    /// 岛体 / 通知胶囊：顶部外翻肩部 + 竖直侧边 + 底部圆角（参数同 `shape::fill`）。
    Notch { rect: Rect, flare: f32, flare_h: f32, radius: f32 },
    /// 停靠在左右边缘的岛体：肩部沿屏幕边缘展开（参数同 `shape::fill_docked`）。
    Docked { rect: Rect, dock: model::Dock, flare: f32, flare_h: f32, radius: f32 },
    /// 圆角矩形（通知详情、提示、浮动确认）。
    Round(Rect, f32),
}

impl GlassShape {
    /// 闭合轮廓（逻辑点）；窗口区域按它裁剪。
    pub fn outline(&self) -> Vec<Pos2> {
        match self {
            Self::Outline(points) => points.clone(),
            Self::Notch { rect, flare, flare_h, radius } => shape::outline(*rect, *flare, *flare_h, *radius),
            Self::Docked { rect, dock, flare, flare_h, radius } => shape::outline_docked(*rect, *dock, *flare, *flare_h, *radius),
            Self::Round(r, radius) => shape::outline(*r, 0.0, 0.5, *radius),
        }
    }
}

/// 一块系统模糊：物理像素的窗口坐标与圆角半径（0 = 直角）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlurPiece {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub radius: f32,
}

/// 把毛玻璃轮廓拆成合成引擎能直接表达的圆角矩形块：
/// 主体向上多延伸一个圆角半径，让顶部两角落在窗口外，只留下底部圆角；
/// 外翻的肩部按物理像素逐行拼出（相邻同宽的行合并），边缘误差不超过半个像素。
pub fn blur_pieces(shapes:&[GlassShape], ppp:f32)->Vec<BlurPiece> {
    if !ppp.is_finite() || ppp<=0. {return Vec::new();}
    let px=|v:f32|(v*ppp).round();
    let mut result=Vec::with_capacity(shapes.len());
    for shape in shapes {
        let (frame,dock,anchor,flare,depth,radius)=match shape {
            GlassShape::Round(bounds,radius)=>{
                let w=px(bounds.right())-px(bounds.left());
                let h=px(bounds.bottom())-px(bounds.top());
                if w>0. && h>0. {result.push(BlurPiece{x:px(bounds.left()),y:px(bounds.top()),w,h,radius:(radius*ppp).clamp(0.,w.min(h)*0.5)});}
                continue;
            }
            GlassShape::Outline(points)=>{
                let bounds=Rect::from_points(points);
                if bounds.is_positive(){result.push(BlurPiece{x:px(bounds.left()),y:px(bounds.top()),w:px(bounds.width()),h:px(bounds.height()),radius:0.});}
                continue;
            }
            GlassShape::Notch{rect,flare,flare_h,radius}=>(*rect,model::Dock::Top,Pos2::ZERO,*flare,*flare_h,*radius),
            GlassShape::Docked{rect,dock,flare,flare_h,radius}=>{
                let (axis,bounds)=shape::EdgeMap::of(*rect,*dock);
                (bounds,*dock,axis.apply(Pos2::ZERO),*flare,*flare_h,*radius)
            }
        };
        if !frame.is_positive() {continue;}
        let (left,right,top,bottom)=(px(frame.left()),px(frame.right()),px(frame.top()),px(frame.bottom()));
        let radius=radius.clamp(0.,frame.width().min(frame.height())*0.5)*ppp;
        // Convert directly from the top-edge coordinate system to the target edge.
        let mut add=|x:f32,y:f32,w:f32,h:f32,radius:f32|{
            let (x,y,w,h)=match dock {
                model::Dock::Top=>(x,y,w,h),
                model::Dock::Bottom=>(x,px(anchor.y)-y-h,w,h),
                model::Dock::Left=>(px(anchor.x)+y,x,h,w),
                model::Dock::Right=>(px(anchor.x)-y-h,x,h,w),
            };
            result.push(BlurPiece{x,y,w,h,radius});
        };
        add(left,top-radius,right-left,bottom-top+radius,radius);
        let physical_depth=depth.min(frame.height()*0.5).max(0.5)*ppp;
        let last=physical_depth.ceil() as u32;
        let mut run=0;
        let mut previous=0.;
        for row in 0..=last {
            let width=if row==last {0.} else {
                let phase=(1.-(row as f32+0.5)/physical_depth).max(0.);
                (flare*ppp*phase.powf(2.4)).round()
            };
            if width!=previous {
                if previous>0. {
                    let y=top+run as f32;
                    let height=(row-run) as f32;
                    add(left-previous,y,previous,height,0.);
                    add(right,y,previous,height,0.);
                }
                previous=width;
                run=row;
            }
            if width<1. {break;}
        }
    }
    result
}

#[cfg(test)]
mod blur_piece_tests {
    use super::*;

    fn covered(pieces: &[BlurPiece], x: f32, y: f32) -> bool {
        pieces.iter().any(|p| {
            if !(x >= p.x && x < p.x + p.w && y >= p.y && y < p.y + p.h) { return false; }
            // 圆角：只判断四角的圆弧外侧
            let r = p.radius;
            let cx = x.clamp(p.x + r, p.x + p.w - r);
            let cy = y.clamp(p.y + r, p.y + p.h - r);
            (x - cx).powi(2) + (y - cy).powi(2) <= r * r + 1e-3
        })
    }

    #[test]
    fn blur_follows_the_island_outline_not_its_bounding_box() {
        for ppp in [1.0, 1.25, 1.5, 2.0] {
            let rect = Rect::from_min_size(Pos2::new(110.0, 0.0), Vec2::new(419.0, 140.0));
            let shape = GlassShape::Notch { rect, flare: 17.6, flare_h: 16.0, radius: 33.0 };
            let pieces = blur_pieces(std::slice::from_ref(&shape), ppp);
            let outline = shape.outline();
            // 轮廓内部的点都被模糊覆盖，外部（含底部圆角外、肩部外）都不覆盖；边缘留 1.5 像素容差。
            let inside = |x: f32, y: f32| {
                let mut c = false;
                let mut prev = *outline.last().unwrap();
                for &next in &outline {
                    if (next.y > y) != (prev.y > y) && x < (prev.x - next.x) * (y - next.y) / (prev.y - next.y) + next.x { c = !c; }
                    prev = next;
                }
                c
            };
            let mut checked = 0;
            for yi in 0..(150.0 * ppp) as i32 {
                for xi in ((80.0 * ppp) as i32..(560.0 * ppp) as i32).step_by(3) {
                    let (x, y) = (xi as f32 + 0.5, yi as f32 + 0.5);
                    let (lx, ly) = (x / ppp, y / ppp);
                    let deep_in = inside(lx, ly) && [(-1.5, 0.0), (1.5, 0.0), (0.0, 1.5), (0.0, -1.5)].iter().all(|(dx, dy)| inside(lx + dx / ppp, (ly + dy / ppp).max(0.01)));
                    let far_out = !inside(lx, ly) && [(-1.5, 0.0), (1.5, 0.0), (0.0, 1.5), (0.0, -1.5)].iter().all(|(dx, dy)| !inside(lx + dx / ppp, ly + dy / ppp));
                    if deep_in { assert!(covered(&pieces, x, y), "{ppp} 缩放下岛体内 ({x},{y}) 没有模糊"); checked += 1; }
                    if far_out && y >= 0.0 { assert!(!covered(&pieces, x, y), "{ppp} 缩放下岛体外 ({x},{y}) 不能出现模糊"); }
                }
            }
            assert!(checked > 1000);
            assert!(pieces.len() < 60, "肩部合并后块数应很少：{}", pieces.len());
        }
    }

    #[test]
    fn docked_blur_follows_the_mapped_outline() {
        for dock in [model::Dock::Left, model::Dock::Right, model::Dock::Bottom] {
            for ppp in [1.0, 1.5] {
                let x = if dock == model::Dock::Left { 0.0 } else { 81.0 };
                let shape = GlassShape::Docked { rect: Rect::from_min_size(Pos2::new(x, 200.0), Vec2::new(419.0, 140.0)), dock, flare: 17.6, flare_h: 16.0, radius: 33.0 };
                let pieces = blur_pieces(std::slice::from_ref(&shape), ppp);
                let outline = shape.outline();
                let inside = |x: f32, y: f32| {
                    let mut c = false;
                    let mut prev = *outline.last().unwrap();
                    for &next in &outline {
                        if (next.y > y) != (prev.y > y) && x < (prev.x - next.x) * (y - next.y) / (prev.y - next.y) + next.x { c = !c; }
                        prev = next;
                    }
                    c
                };
                let mut checked = 0;
                for yi in ((170.0 * ppp) as i32..(370.0 * ppp) as i32).step_by(2) {
                    for xi in (0..(500.0 * ppp) as i32).step_by(3) {
                        let (px, py) = (xi as f32 + 0.5, yi as f32 + 0.5);
                        let (lx, ly) = (px / ppp, py / ppp);
                        let near = [(-1.5, 0.0), (1.5, 0.0), (0.0, 1.5), (0.0, -1.5)];
                        let deep_in = inside(lx, ly) && near.iter().all(|(dx, dy)| inside((lx + dx / ppp).clamp(0.01, 499.99), ly + dy / ppp));
                        let far_out = !inside(lx, ly) && near.iter().all(|(dx, dy)| !inside(lx + dx / ppp, ly + dy / ppp));
                        if deep_in { assert!(covered(&pieces, px, py), "{dock:?} {ppp}: 岛体内 ({px},{py}) 没有模糊"); checked += 1; }
                        let on_canvas = lx > 0.5 && lx < 499.5 && (dock!=model::Dock::Bottom || ly<340.0);
                        if far_out && on_canvas { assert!(!covered(&pieces, px, py), "{dock:?} {ppp}: 岛体外 ({px},{py}) 不能有模糊"); }
                    }
                }
                assert!(checked > 1000);
            }
        }
    }

    #[test]
    fn collapsing_pill_blur_radius_fits_the_physical_bounds() {
        for ppp in [1.0,1.25,1.5,2.0] {
            for height in [30.02,30.3,30.49,30.5,30.8,31.0,31.2,32.1,35.3] {
                let rect=Rect::from_min_size(Pos2::new(230.23,6.0),Vec2::new(179.31,height));
                let radius=15.0+(height-30.0)*0.1;
                let pieces=blur_pieces(&[GlassShape::Round(rect,radius)],ppp);
                assert_eq!(pieces.len(),1);
                let p=pieces[0];
                assert!(p.radius*2.0<=p.w.min(p.h),"收起时圆弧不能超过物理边界：ppp={ppp}, height={height}, piece={p:?}");
                assert_eq!(p.x+p.w,(rect.right()*ppp).round(),"模糊与岛体右边界应使用同一像素位置");
                assert_eq!(p.y+p.h,(rect.bottom()*ppp).round(),"模糊与岛体下边界应使用同一像素位置");
            }
        }
    }

    #[test]
    fn rounded_rectangles_and_empty_shapes() {
        let pieces = blur_pieces(&[GlassShape::Round(Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(100.0, 40.0)), 10.0)], 1.5);
        assert_eq!(pieces, vec![BlurPiece { x: 15.0, y: 30.0, w: 150.0, h: 60.0, radius: 15.0 }]);
        assert!(blur_pieces(&[GlassShape::Notch { rect: Rect::NOTHING, flare: 5.0, flare_h: 8.0, radius: 12.0 }], 1.0).is_empty());
        // 极简细条：没有肩部，只有一块
        let tiny = blur_pieces(&[GlassShape::Notch { rect: Rect::from_min_size(Pos2::new(298.0, 0.0), Vec2::new(44.0, 4.5)), flare: 0.0, flare_h: 8.0, radius: 2.25 }], 1.25);
        assert_eq!(tiny.len(), 1);
    }
}

pub use crate::dabai_gestures::GazeWatch;

pub struct FrameOut {
    /// 原生窗口应保留的可见区域（相对 `win` 左上角）。
    pub region: Rect,
    /// 实际收稳的小条轮廓，不包含透明的画布或更大的鼠标感应区域。
    pub collapsed_strip: Option<Rect>,
    /// 毛玻璃 + 系统模糊时，替代 `region` 的贴合轮廓；其余情况为 None。
    pub glass: Option<Vec<GlassShape>>,
    /// 是否在 glass 轮廓下方显示系统模糊；兼容渲染只借轮廓裁剪时为 false。
    pub blur: bool,
    #[cfg(all(windows, feature = "sdk-material"))]
    pub(crate) material_layer: Option<crate::material::Layer>,
    /// 常驻条实际占用的窗口轮廓，透明留白交给下层窗口。
    pub resident_clip: Option<Vec<GlassShape>>,
    /// 鼠标命中区（相对 `win` 左上角），区域外点击穿透到下层窗口。
    pub hit: Rect,
    /// 切到较矮页面时，原页边缘临时保留的续滚范围，不参与绘制或点击命中。
    pub page_scroll_area: Option<Rect>,
    /// 光标停在原触发区的岛外部分时，由原生监视线程检测移动。
    pub watch_outside_hover: bool,
    /// Cursor motion can wake the root without widening its native input region.
    pub face_gaze: Option<GazeWatch>,
    pub face_blinking: bool,
    /// 极简细条只感应悬停，鼠标点击交给下面的应用。
    pub click_through: bool,
    pub notice_hit: Option<Rect>,
    pub source_hits: Vec<Rect>,
    /// 当前可点击的通知范围（相对 `win` 左上角），供顶部任务栏遮挡判断。
    pub top_bar_notice: Option<Rect>,
    /// 文件拖入感应区；独立于普通鼠标命中区。
    pub file_drop_zone: Option<Rect>,
    /// 展开状态立即生效，不等待展开动画结束。
    pub expanded: bool,
    pub editing: bool,
    pub animating: bool,
    /// 岛或浮层的外接范围还在变化，保持本轮动画的原生外框。
    pub geometry_transitioning: bool,
    /// 当前帧正在绘制翻页过渡。
    pub page_transition: bool,
    /// 喝水页的百分比环和柱状图正在切换。
    pub water_view_transition: bool,
    /// 展开、收起、翻页或内容滚动仍有画面需要逐帧交付。
    pub interactive_transition: bool,
    pub repaint_after: std::time::Duration,
    pub cmds: Vec<Cmd>,
}

impl FrameOut {
    pub fn visible_region(&self, screen_locked: bool, fullscreen_hidden: bool) -> Option<Rect> {
        if screen_locked { None } else if fullscreen_hidden { self.collapsed_strip } else { Some(self.region) }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    Focus,
    Rest,
}

impl Phase {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Phase::Focus => crate::tr!("专注时间", "Focus time"),
            Phase::Rest => crate::tr!("休息", "Break"),
        }
    }
}

pub(crate) struct Pomo {
    pub phase: Phase,
    pub remaining: f32,
    pub running: bool,
}

impl Pomo {
    pub(crate) fn reset_remaining(&mut self, seconds: f32) {
        self.remaining=seconds;
    }
}

/// 本地歌词（酷狗、汽水）每 5 秒复查，最多约 1 分钟；网络失败每 30 秒重试，最多约 5 分钟。手动点重试会重新计数。
const NETWORK_RETRIES:u32=10;

/// 与 `format!("{title}|{artist}|{duration:.0}")` 等价，但不分配内存：界面每帧要比较好几次。
fn lyric_key_matches(key:&str,media:&NowPlaying)->bool {
    use std::io::Write;
    let Some(rest)=key.strip_prefix(media.title.as_str()).and_then(|rest|rest.strip_prefix('|')) else{return false;};
    let Some(rest)=rest.strip_prefix(media.artist.as_str()).and_then(|rest|rest.strip_prefix('|')) else{return false;};
    let mut buffer=[0u8;32];
    let mut cursor=std::io::Cursor::new(&mut buffer[..]);
    if write!(cursor,"{:.0}",media.duration).is_err(){return rest==format!("{:.0}",media.duration);}
    let written=cursor.position() as usize;
    rest.as_bytes()==&buffer[..written]
}

#[test]
fn lyric_key_matches_the_formatted_key_without_allocating(){
    for (title,artist,duration) in [("歌","手",120.4),("A|B","C",0.0),("歌","",239.5),("歌","手",240.5),("","",f64::NAN),("t","a",1e30)] {
        let media=NowPlaying{title:title.into(),artist:artist.into(),duration,..Default::default()};
        let key=format!("{}|{}|{:.0}",title,artist,duration);
        assert!(lyric_key_matches(&key,&media),"{key}");
        assert!(!lyric_key_matches(&format!("{key}0"),&media));
        assert!(!lyric_key_matches(&format!("x{key}"),&media));
    }
}

/// 发起歌词查询时的歌曲信息，用来判断之后的变化是换歌还是信息补全。
#[derive(Clone,Debug,Default)]
pub(crate) struct LyricSong {pub source:String,pub title:String,pub artist:String,pub duration:f64,pub song_id:Option<u64>}
impl LyricSong {
    fn of(source: &NowPlaying) -> Self {
        let NowPlaying { source: player, title, artist, duration, song_id, .. }=source;
        Self{ title: title.to_owned(), artist: artist.to_owned(), source: player.to_owned(), song_id:*song_id, duration:*duration }
    }
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum SongChange {
    /// 换了一首歌：立即清空旧歌词并重新查询。
    Different,
    /// 同一首，只是时长、写法等补全：已有同步歌词时不再查询。
    Same,
    /// 同一首，署名有补全：重新查询，但查询期间继续显示已有歌词。
    Refined,
}

fn song_change(previous:&LyricSong,media:&NowPlaying)->SongChange {
    use SongChange::{Different, Refined, Same};
    if !previous.source.eq_ignore_ascii_case(&media.source) { return Different; }
    if let Some((old,new))=previous.song_id.zip(media.song_id) {return if old==new{Same}else{Different};}
    let duration_stable=previous.duration<=0. || media.duration<=0. || !((previous.duration-media.duration).abs()>3.);
    if duration_stable {
        if let Some(same_artist)=lyrics::song_relation(&previous.title,&previous.artist,&media.title,&media.artist) {
            return if same_artist { Same } else { Refined };
        }
    }
    Different
}

fn lyric_query_fields(media: &NowPlaying) -> (String, String) {
    if media.artist.trim().is_empty() {
        if let Some(pair) = lyrics::split_title_artist(&media.title) { return pair; }
    }
    (media.title.clone(), media.artist.clone())
}

#[test]
fn music_resident_separates_caption_credits_only_for_lyric_lookup() {
    let mut track = NowPlaying { title: "Starlit - Jino".into(), ..Default::default() };
    assert_eq!(lyric_query_fields(&track), ("Starlit".into(), "Jino".into()));
    assert_eq!(track.title, "Starlit - Jino");
    track.artist = "Live band".into();
    assert_eq!(lyric_query_fields(&track), (track.title.clone(), track.artist.clone()));
    track.artist.clear();
    track.title = "Starlit - Mix - Live".into();
    assert_eq!(lyric_query_fields(&track), (track.title, String::new()));
}

/// 等待旧请求结束后再发起的在线查询（同一时间只保留一个网络线程）。
pub(crate) struct LyricsJob {
    source:String,title:String,artist:String,duration:f64,song_id:Option<u64>,
    manual:bool,
}

#[derive(Default)]
pub(crate) struct LyricsState {
    pub key: String,
    /// 本次查询对应的歌曲；为空表示还没有按歌曲发起过查询。
    pub song: Option<LyricSong>,
    /// 新歌的查询在上一条请求结束后执行。
    pub pending: Option<LyricsJob>,
    pub scroll_animation_started: bool,
    // Disposable overrides for this lyric result. Never seek or change the global delay.
    pub line_anchor: Option<(f64, f64)>,
    pub browsing_line: Option<(usize, f64)>,
    pub loading: bool,
    pub error: Option<lyrics::FetchError>,
    pub retry_at: Option<f64>,
    /// 发起本次查询时已知的歌曲 ID；之后才拿到 ID 且还没有同步歌词时，按 ID 再查一次。
    pub song_id: Option<u64>,
    /// 同一首歌已自动重试的次数；达到上限后停止，避免整首歌期间反复读盘或联网。
    pub attempts: u32,
    /// 用户点了「重试」：下一次查询跳过近期「没有歌词」的记录。
    pub manual_retry: bool,
    pub lyrics: Option<lyrics::Lyrics>,
    pub rx: Option<std::sync::mpsc::Receiver<Result<(lyrics::Lyrics,bool), lyrics::FetchError>>>,
    pub duration_rx: Option<std::sync::mpsc::Receiver<f64>>,
    pub recording_seconds: Option<f64>,
}

struct PositionDrag {
    original_display:String,
    original_monitor:Option<String>,
    start: Vec2,
    /// 本段拖动的起始偏移（未取整，换边后重置），单位与 `island_offset` 相同。
    offset: f32,
    original: (model::Dock, i32),
    /// Pointer distance from the original edge, before the expanded card folds under the grip.
    normal_grab: f32,
    original_along: f32,
}

// ---------- 拖动位置动效 ----------
/// 原地按住这么久即「拿起」岛体，不必先移动鼠标。
const LIFT_HOLD: f64 = 0.12;
/// 拿起 / 放下：略欠阻尼，提起时轻轻弹一下，放下时回落。
const LIFT_K: (f32, f32) = (420.0, 0.38);
/// 拿起后放大：沿停靠边方向 / 离开停靠边方向。
const LIFT_SCALE: (f32, f32) = (0.08, 0.14);
/// 窗口跟手：明显拖尾并略微冲过光标；松手后落位回弹一两下。
const GLIDE_FOLLOW: (f32, f32) = (320.0, 0.72);
const GLIDE_SETTLE: (f32, f32) = (380.0, 0.38);
/// 移动越快沿运动方向拉得越长（最多 22%），厚度方向相应收窄。
const STRETCH_MAX: f32 = 0.22;
const STRETCH_SPEED: f32 = 1400.0;
/// 吸附范围（`island_offset` 单位）：居中和拖动前的位置。
const DRAG_MAGNET: f32 = 5.0;
/// 吸住居中后要拖出更远才松开，停在中间时稳稳「咬住」，不会被手抖带走。
const CENTER_RELEASE: f32 = 9.0;
/// 离居中多近开始浮现轮廓描边（`island_offset` 单位）。
const CENTER_GUIDE_RANGE: f32 = 24.0;
/// 吸附瞬间沿轮廓从中心向两端扫开的光，持续时长（秒）。
const CENTER_SWEEP: f64 = 0.55;
/// 已居中的提示色（绿）：岛体描边、外发光和扫光统一用它，颜色本身就是「对准了」。
const CENTER_TINT: (f32, f32, f32) = (88.0, 222.0, 140.0);



pub struct App {
    pub(crate) atmosphere:crate::atmosphere::State,
    pub(crate) desk:crate::capsule_desk::Desk,
    pub(crate) dabai:crate::dabai::Runtime,
    #[cfg(windows)]
    pub(crate) wireless_enhancement: crate::bt::halo_component::Component,
    pub opts: Options,
    pub settings: model::Settings,
    /// 由主程序应用原生截图保护后再保存。
    pub capture_exclusion_request: Option<bool>,
    /// 截图和录屏隐藏未能生效时，在设置中显示原因。
    pub capture_exclusion_error: Option<String>,
    #[cfg(all(windows, feature = "sdk-material"))]
    pub material_active_id: Option<String>,
    #[cfg(all(windows, feature = "sdk-material"))]
    pub material_unavailable: bool,
    #[cfg(all(windows, feature = "sdk-material"))]
    material_appearance: crate::material::Appearance,
    /// Actual GPU backend, including the DirectComposition surface shared across themes.
    pub render_compat_running: bool,
    pub(crate) render_compat_at_startup: bool,
    pub(crate) todos: model::TodoList,
    pub(crate) water: model::Water,
    pub(crate) shelf: model::Shelf,

    // 形变
    pub(crate) w: Spring,
    pub(crate) h: Spring,
    /// 完全展开时的版面高度。切页时与外壳同步变化，开合进度不会因目标页变高而倒退。
    pub(crate) page_height: Spring,
    pub(crate) open: bool,
    hold_open: bool,
    /// 顶栏为图钉让位的动画进度。
    pub(crate) hold_slot: f32,
    hover_since: Option<f64>,
    hover_anchor: Option<(Pos2, bool)>,
    leave_since: Option<f64>,
    /// 本次展开前的悬停范围，以画布中心为原点。
    hover_open_area: Option<Rect>,
    indicator_hover_areas: [Option<Rect>; 2],
    /// 前台切换导致的强制收起：光标离开前不再自动展开。
    pub hover_lock: bool,
    pub(crate) reveal: f32,
    position_drag: Option<PositionDrag>,
    resident_press: Option<(Pos2, Rect)>,
    resident_sort: Option<resident_reorder::Drag>,
    resident_pet_press: Option<Pos2>,
    pull: crate::liquid_drag::Pull,
    /// 拖动中和松手落位期间的窗口位置（未取整），落定后回到 `settings.island_offset`。
    drag_glide: Option<anim::Spring>,
    /// 拿起程度 0..1（可略过冲）与速度拉伸量，只影响岛体外形，不影响展开进度。
    drag_lift: anim::Spring,
    seam_guide:f32,
    crossed_at:f64,
    drag_stretch: anim::Spring,
    /// 拖动时是否吸在居中；进入吸附的时刻用于触发扫光和「咔嗒」。
    pub(crate) center_locked: bool,
    center_lock_at: f64,
    /// 居中描边可见度 0..1（越靠近居中越清晰）与「已居中」点亮程度 0..1。
    pub(crate) center_guide: f32,
    pub(crate) center_lock_a: f32,
    /// 光标停在日期时间拖动区的起始时间：停留越久把手提示越明显，划过不打扰。
    strip_wake: Option<StripWake>,
    strip_home_anchor: Option<Pos2>,
    grip_hover_since: Option<f64>,

    // 切页
    pub(crate) page: usize,
    page_from: usize,
    page_from_offset: f32,
    page_from_elapsed: f32,
    page_scroll_area: Option<Rect>,
    page_dir: f32,
    page_t0: f64,
    dots: [Spring; 11],
    wheel_delta: f32,
    pub(crate) content_scroll: Option<(egui::Id, f32)>,
    wheel_at: f64,
    wheel_page_at: f64,

    // 拖入
    pub(crate) drag_hot: bool,
    drag_departing: bool,
    pub(crate) drag_a: f32,
    drag_saved: Option<usize>,

    // 中转站
    pub(crate) shelf_scroll: Spring,
    pub(crate) shelf_first: usize,
    pub(crate) shelf_menu_rect: Option<Rect>,
    pub(crate) shelf_x: HashMap<PathBuf, Spring>,
    pub(crate) shelf_born: HashMap<PathBuf, f64>,
    pub(crate) icons: crate::icons::Cache,
    pub(crate) avoidance: crate::avoidance::Picker,
    pub(crate) confirm_clear: Option<f64>,
    /// 独立剪贴板卡片的记录与滚动位置。
    pub clipboard: crate::clipboard::Shared,
    pub(crate) clip_first: usize,
    pub(crate) clip_confirm_clear: Option<f64>,

    // 饮水
    pub(crate) water_ring: Spring,
    pub(crate) water_ml: f32,
    pub(crate) water_view: usize,
    pub(crate) water_view_t: Spring,
    pub(crate) sit_view_t: Spring,
    /// 饮水页当前是否显示「站立提醒」。
    pub(crate) sit_mode: bool,
    /// 健康提醒设置里是否打开了「提醒时段」二级页（时段 + 午休）。
    pub(crate) health_time: bool,
    pub(crate) remind_t: Spring,
    pub(crate) last_reminder: f64,
    pub(crate) health_pending: [bool;2],
    pub(crate) fullscreen_hidden: bool,
    /// 久坐计时起点，确认提醒或点「起身了」后重置。
    pub(crate) sit_start: f64,
    pub(crate) sit_t: Spring,

    // 专注
    pub(crate) pomo: Pomo,
    pub(crate) settings_editing: bool,
    pub(crate) ring_shown: Spring,
    pub(crate) reset_spin: Spring,

    // 待办
    pub(crate) adding: bool,
    pub(crate) editing: Option<usize>,
    pub(crate) buf: String,
    pub(crate) todo_input_focused: bool,
    pub(crate) todo_pop: Spring,

    // 音乐
    pub(crate) ly: LyricsState,
    pub(crate) ly_worker: Option<std::thread::JoinHandle<()>>,
    pub(crate) show_lyrics: bool,
    media_anchor: (String, f64, f64, bool),
    pub(crate) media: NowPlaying,
    pub(crate) music_artwork: Option<(std::sync::Arc<egui::ColorImage>,egui::TextureHandle)>,

    pub(crate) forced_open_until:f64,
    pub settings_open:bool,
    pub(crate) about:crate::about::About,
    settings_window:std::sync::Arc<std::sync::Mutex<crate::settings_window::State>>,
    pub displays:Vec<crate::display_layout::Display>,
    pub(crate) browser_at_top:bool,
    pub(crate) browser_minimal_active:bool,
    // Re-entering the same registered app after using the settings window is a fresh activation.
    avoidance_foreground_changed:bool,
    /// 毛玻璃着色量（平滑过渡，避免背景变化时闪烁）；0 表示尚未初始化。
    glass_tint:f32,
    frost_light:f32,
    liquid_light:bool,
    pub(crate) fluid:crate::fluid::Fluid,
    pub(crate) fluid_origin:Pos2,
    fluid_art:Option<egui::TextureId>,
    fluid_title:String,
    screen:Option<Rect>,
    horizontal_width: f32,
    pub(crate) settings_focus_requested:bool,
    pub(crate) settings_tab:usize,
    pub(crate) settings_category:usize,
    pub messenger_statuses:std::collections::HashMap<Messenger,String>,
    pub(crate) notification_apps:model::NotificationApps,
    pub(crate) subpage:Option<usize>,
    pub(crate) task_dialog:Option<crate::extras::TaskDraft>,
    pub listener_status: String,
    pub(crate) notification_bell_until: f64,
    pub(crate) notification_bell_at: f64,
    pub(crate) notice: Option<Alert>,
    pub(crate) hud_notice: Option<Alert>,
    pub(crate) hud_alpha: f32,
    notice_width: Spring,
    pub(crate) notice_details: bool,
    pub pending_messengers:Vec<Unread>,
    messenger_scroll: f32,
    pub(crate) alerts: std::collections::VecDeque<Alert>,
    pub(crate) history: std::collections::VecDeque<Alert>,
    pub(crate) pending: Vec<Cmd>,
    pub(crate) todo_first: usize,
    pub(crate) todo_choosing: bool,
    pub(crate) pet: crate::pet::Pet,
    pub(crate) last_drink: Option<(u32, usize)>,
    // 其它
    toast: Option<(String, f64)>,
    toast_below: bool,
    last_input: f64,
    system_idle: Option<f64>,
    last_cursor: Option<Pos2>,
    pet_a: f32,
    last_t: Option<f64>,
    pub(crate) t: f64,
    pub(crate) dt: f32,
    pub(crate) today: String,
    pub(crate) current_hour: usize,
    pub(crate) cursor_local: Option<Pos2>,
    started: bool,
    /// v0.5.4：音量条展示值（拖动时先用本地值，随后跟上系统回报）。
    pub(crate) volume_ui: Option<(u32, bool)>,
    /// 拖动/滚轮刚改过音量，这段时间内系统回声不再单独弹一条。
    pub(crate) volume_quiet_until: f64,
    /// 音量条填充的缓动量（0..1），让数值变化有「量感」。
    pub(crate) volume_a: f32,
    pub(crate) music_volume_ui: Option<(u32,bool)>,
    pub(crate) music_volume_quiet_until: f64,
    pub(crate) music_volume_open: bool,
    /// 拖动进度条松手后先用本地目标值显示：播放器回报新位置有延迟，等追上、换歌或超时再交还（来自 PR #162）。
    pub(crate) music_seek_ui: Option<(f64,String)>,
    pub(crate) music_seek_quiet_until: f64,
    /// 点了上一首 / 下一首的时刻：先本地把进度归零，等播放器报回新歌位置再交还。
    pub(crate) music_restart_at: Option<f64>,
    /// 上一次看到的蓝牙设备，用来只在连接/断开时提示一次。
    pub(crate) radio_peers:std::collections::HashMap<String,bool>,
    pub(crate) receiver_links: Option<Vec<crate::bluetooth_ui::ConnectedDevice>>,
    pub(crate) bt_shown: Vec<crate::bluetooth_ui::ConnectedDevice>,
    pub(crate) wireless_devices: Vec<crate::bt::Device>,
    pub(crate) wireless_offset: usize,
    pub(crate) wireless_focus: Option<String>,
    /// 展开电量页的时刻，用于入场动效；离开页面或收起后清空。
    pub(crate) wireless_enter_at: Option<f64>,
    pub(crate) wireless_fx: std::collections::HashMap<String,crate::bluetooth_ui::WirelessFx>,
    pub(crate) wireless_alerted: std::collections::HashMap<(String,crate::extras::WirelessEvent),f64>,
    /// 每台已连接设备第一次出现的时刻；用来区分“正在读取电量”和“设备不提供电量”。
    pub(crate) wireless_seen_at: std::collections::HashMap<String,f64>,
    pub(crate) bt_initialized: bool,
    /// v0.5.5：邮件账号、最近邮件与设置表单。
    pub(crate) mail: MailState,
    /// 岛内详情与独立阅读窗口各保留一份排版缓存。
    mail_lines_cache: Vec<(std::sync::Arc<str>, std::sync::Arc<str>, u32, std::sync::Arc<Vec<crate::mail_format::Line>>)>,
    /// v0.5.6：日历（CalDAV）配置、未来 24 小时事件与设置表单。
    pub(crate) calendar: CalendarState,
    pub(crate) quota: crate::quota_ui::State,
    /// 天气页的当前数据与后台拉取状态。
    pub(crate) weather: crate::weather::State,
    pub(crate) weather_source: crate::weather_source_ui::State,
    pub(crate) resident: bar::Motion,
    pub(crate) payroll:crate::payroll::Cache,
    pub(crate) performance: crate::performance::Monitor,
    pub(crate) resident_power: (Option<u8>,bool),
}

impl App {
    pub fn new(ctx: &egui::Context, opts: Options) -> Self {
        theme::load_fonts(ctx);
        egui_extras::install_image_loaders(ctx);
        ctx.set_theme(egui::ThemePreference::Dark);
        ctx.set_visuals(egui::Visuals::dark());
        ctx.style_mut(|s| {
            s.interaction.selectable_labels = false;
            s.visuals.text_cursor.stroke = egui::Stroke::new(1.5_f32, theme::BLUE);
            s.visuals.selection.bg_fill = theme::alpha_blue(0.45);
        });
        let settings = model::Settings::load();
        crate::locale::set(settings.language);
        let clipboard_on = settings.clipboard_history;
        let (bw, bh) = if settings.minimal { (BAR_W_MIN, BAR_H_MIN) } else { (BAR_W, BAR_H) };
        let focus_seconds=settings.focus_minutes as f32*60.0;
        let initial_lyrics=settings.lyrics_enabled;
        let initial_page = Self::visible_navigation_pages(&settings).next().unwrap_or(MUSIC_PAGE);
        let weather_source=crate::weather_source_ui::State::load();
        let weather=weather_source.load_weather(&settings.weather_city,settings.weather_position.as_ref());
        Self {
            #[cfg(windows)]
            wireless_enhancement: crate::bt::halo_component::Component::load(model::config_dir().join("wireless-battery")),
            opts,
            render_compat_running: settings.render_compat,
            render_compat_at_startup: settings.render_compat,
            settings,
            capture_exclusion_request: None,
            capture_exclusion_error: None,
            #[cfg(all(windows, feature = "sdk-material"))]
            material_active_id: None,
            #[cfg(all(windows, feature = "sdk-material"))]
            material_unavailable: false,
            #[cfg(all(windows, feature = "sdk-material"))]
            material_appearance: Default::default(),
            todos: model::TodoList::load(),
            water: model::Water::default(),
            shelf: model::Shelf::load(),
            w: Spring::new(bw, CLOSE.0, CLOSE.1),
            h: Spring::new(bh, CLOSE.0, CLOSE.1),
            page_height: Spring::new(PH, OPEN_H.0, OPEN_H.1),
            open: false,
            hover_since: None,
            hover_anchor: None,
            leave_since: None,
            hover_open_area: None,
            indicator_hover_areas: [None; 2],
            hover_lock: false,
            hold_open: false,
            hold_slot: 0.0,
            reveal: 0.0,
            position_drag: None,
            resident_press: None,
            resident_sort: None,
            resident_pet_press: None,
            pull: Default::default(),
            drag_glide: None,
            seam_guide:0.0, crossed_at:f64::NEG_INFINITY,
            drag_lift: anim::Spring::new(0.0, LIFT_K.0, LIFT_K.1),
            drag_stretch: anim::Spring::new(0.0, 260.0, 0.6),
            center_locked: false,
            center_lock_at: -10.0,
            center_guide: 0.0,
            avoidance_foreground_changed: false,
            center_lock_a: 0.0,
            strip_wake: None,
            strip_home_anchor: None,
            grip_hover_since: None,
            page: initial_page,
            page_from: initial_page,
            page_from_offset: 0.0,
            page_from_elapsed: PAGE_TURN_DURATION,
            page_scroll_area: None,
            page_dir: 1.0,
            page_t0: -10.0,
            dots: std::array::from_fn(|i| Spring::new(if i == initial_page { 16.0 } else { 4.0 }, 380.0, 0.86)),
            wheel_delta: 0.0,
            content_scroll: None,
            wheel_at: -1.0,
            wheel_page_at: -1.0,
            drag_hot: false,
            drag_departing: false,
            drag_a: 0.0,
            drag_saved: None,
            shelf_scroll: Spring::new(0.0, 300.0, 0.9),
            shelf_first: 0,
            shelf_menu_rect: None,
            shelf_x: HashMap::new(),
            shelf_born: HashMap::new(),
            icons: Default::default(), avoidance: Default::default(),
            confirm_clear: None,
            desk:crate::capsule_desk::Desk::load(),
            dabai:Default::default(),
            clipboard: crate::clipboard::Shared::new(clipboard_on),
            clip_first: 0,
            clip_confirm_clear: None,
            water_ring: Spring::new(0.0, 120.0, 0.9),
            water_ml: 0.0,
            water_view: 0,
            water_view_t: Spring::new(0.0, 200.0, 0.9),
            sit_view_t: Spring::new(0.0, 200.0, 0.9),
            sit_mode: false,
            health_time: false,
            remind_t: Spring::new(1.0, 400.0, 0.8),
            last_reminder: 0.0,
            health_pending: model::load_health_pending(),
            fullscreen_hidden: false,
            sit_start: 0.0,
            sit_t: Spring::new(1.0, 400.0, 0.8),
            pomo: Pomo {
                phase: Phase::Focus, remaining: focus_seconds, running: false,
            }, settings_editing:false,
            ring_shown: Spring::new(1.0, 160.0, 0.95),
            reset_spin: Spring::new(0.0, 160.0, 0.82),
            adding: false,
            todo_input_focused: false,
            editing: None,
            buf: String::new(),
            todo_pop: Spring::new(0.0, 500.0, 0.45),
            ly: LyricsState::default(),
            ly_worker: None,
            show_lyrics: initial_lyrics,
            media_anchor: (String::new(), 0.0, 0.0, false),
            atmosphere:Default::default(),
            media: NowPlaying::default(),
            music_artwork: None,
            forced_open_until:0.0, settings_open:false, about:Default::default(), settings_window:std::sync::Arc::new(std::sync::Mutex::new(crate::settings_window::State::load())), displays:Vec::new(), browser_at_top:false, browser_minimal_active:false, glass_tint:0.0, frost_light:0., liquid_light:false, fluid:Default::default(), fluid_origin:Pos2::ZERO, fluid_art:None, fluid_title:String::new(), screen:None, horizontal_width:WIN_W, settings_focus_requested:false, settings_tab:0, settings_category:0, messenger_statuses:Default::default(), notification_apps:model::NotificationApps::load(), subpage:None, task_dialog:None,
            listener_status: crate::tr!("尚未连接", "Not connected").into(),
            notification_bell_until: 0.0, notification_bell_at: -10.0, notice: None, hud_notice: None, hud_alpha: 0.0, notice_width:Spring::new(0.0,CLOSE.0,CLOSE.1), notice_details:false, pending_messengers:Vec::new(), messenger_scroll:0.0, alerts: Default::default(), history: Default::default(), pending: vec![],
            todo_first: 0, todo_choosing: false, pet: Default::default(), last_drink: None,
            toast: None, toast_below: false,
            last_input: 0.0, system_idle: None,
            last_cursor: None,
            pet_a: 0.0,
            last_t: None,
            t: 0.0,
            dt: 0.0,
            today: String::new(), current_hour: 0,
            cursor_local: None,
            started: false,
            volume_ui: None,
            volume_quiet_until: 0.0,
            volume_a: 0.0,
            music_volume_ui: None,
            music_volume_quiet_until: 0.0,
            music_volume_open: false,
            music_seek_ui: None,
            music_seek_quiet_until: 0.0,
            music_restart_at: None,
            radio_peers:Default::default(),receiver_links:None, bt_shown: Vec::new(), wireless_devices:Vec::new(),wireless_offset:0,wireless_focus:None,wireless_enter_at:None,wireless_fx:Default::default(),wireless_alerted:Default::default(),wireless_seen_at:Default::default(),
            bt_initialized: false,
            mail: MailState { accounts: mail::load_accounts(), ..Default::default() },
            mail_lines_cache: Vec::new(),
            calendar: CalendarState::load(),
            quota: crate::quota_ui::State::load(),
            weather,
            weather_source,
            payroll:Default::default(), performance: Default::default(), resident: Default::default(), resident_power:(None,false),
        }
    }

    #[cfg(windows)]
    pub fn wireless_compat_store(&self) -> crate::bt::compat::Store {

        let store = crate::bt::compat::Store::shipped();
        store.with_component(self.wireless_enhancement.clone())
    }

    #[cfg(all(windows, feature = "sdk-material"))]
    pub fn material_spec(&self) -> Option<crate::material::Builtin> {
        (self.settings.skin==model::Skin::Liquid).then(crate::material::Builtin::liquid)
    }

    #[cfg(all(windows, feature = "sdk-material"))]
    pub fn deactivate_material(&mut self) -> Result<(), String> {
        self.settings.skin = model::Skin::GlassDark;
        self.settings.glass_blur = true;
        self.settings.save();
        Ok(())
    }







    fn sync_device(&mut self, env: &Env) {
        self.sync_wireless(env);
        if self.t >= self.volume_quiet_until {
            if let Some(volume) = env.volume {
                self.volume_ui = Some(volume);
            }
        }
    }
    /// 距离上次交互的秒数（小精灵出现的依据）。
    pub fn idle_for(&self) -> f64 {
        self.system_idle.unwrap_or(self.t - self.last_input)
    }

    pub(crate) fn open_dock_controls(&mut self){
        self.notice=None;
        self.choose_tab(&crate::dabai::Tab::Controls);
        self.open=true;
        self.forced_open_until=self.t+4.;
        self.tune_morph(true);
        self.w.target=PW;
        self.h.target=self.expanded_height();
    }
    pub fn show_page(&mut self,page:usize) {
        if !self.module_on(page) {
            self.open_page_settings(page);
            return;
        }
        self.notice=None;
        self.go(page,1.0);
        self.open=true; self.forced_open_until=self.t+4.0;
        self.tune_morph(true);
        self.w.target=PW;self.h.target=self.expanded_height();
    }
    pub(crate) fn window_layout(&self)->std::sync::MutexGuard<'_,crate::settings_window::State>{
        self.settings_window.lock().unwrap_or_else(|e|e.into_inner())
    }

    pub fn save_window_before_exit(&self){self.window_layout().close();}

    #[cfg(windows)]
    pub fn start_tray(&self,state:crate::tray::State)->Option<crate::tray::Tray>{
        let layout=self.settings_window.clone();
        // 原生文件选择框会占用界面线程，托盘退出时直接保存最近一次观察到的布局。
        crate::tray::Tray::start_with_exit(state,move||{layout.lock().unwrap_or_else(|e|e.into_inner()).close();})
    }

    pub fn open_about(&mut self) {
        self.settings_tab = 9;
        self.open_settings();
    }
    pub fn open_appearance(&mut self) {
        self.settings_tab = crate::extras::SETTINGS_TAB_APPEARANCE;
        self.open_settings();
    }
    pub fn page(&self) -> usize {
        self.page
    }
    /// 打开健康提醒设置里的「提醒时段」二级页（演示录制用）。
    pub fn show_health_time(&mut self) { self.health_time = true; }
    /// 切到饮水页的久坐屏，并假定已连续久坐 minutes 分钟（演示录制用）。
    pub fn show_sit_view(&mut self, minutes: f64) {
        self.show_page(WATER_PAGE);
        self.sit_mode = true;
        self.sit_start = self.t - minutes * 60.0;
    }

    // ---------- 功能模块：页面开关即模块开关，关闭后页面隐藏、后台同步和提醒一并停止 ----------





    pub(crate) fn navigation_pages(&self) -> impl Iterator<Item = usize> + '_ {
        Self::visible_navigation_pages(&self.settings)
    }

    fn visible_navigation_pages(settings: &model::Settings) -> impl Iterator<Item = usize> + '_ {
        settings.page_order.iter().copied().filter(|&page| settings.visible_pages[page])
    }

    pub(crate) fn navigation_page_name(&self, page: usize) -> &str {
        let names = if crate::locale::is_english() { &PAGE_NAMES_ENGLISH } else { &PAGE_NAMES };
        if let Some(name)=names.get(page) {return name;}
        crate::tr!("页面管理", "Pages")
    }

    fn page_settings_tab(&self, page: usize) -> usize {
        PAGE_SETTINGS_TABS.get(page).copied().unwrap_or(crate::extras::SETTINGS_TAB_PAGES)
    }

    pub(crate) fn open_feature_settings(&mut self,page:usize){self.open_page_settings(page);}
    fn open_page_settings(&mut self, page: usize) {
        self.settings_tab = self.page_settings_tab(page);
        self.open_settings();
    }





    /// OLED 像素偏移只在收起动画完成、没有鼠标交互、不在编辑时移动；
    /// 展开、点击、拖拽时保持当前位置，避免面板内容和位移一起跳。
    pub fn oled_shift_idle(&self,ctx:&egui::Context) -> bool {
        crate::oled_shift::should_move(self.open, self.position_drag.is_some() || self.pull.settling() || self.drag_glide.is_some(), self.is_editing())
            && self.hover_since.is_none() && !self.drag_hot
            && self.w.settled(PW) && self.h.settled(self.expanded_height())
            && self.drag_lift.settled(1.0) && self.drag_stretch.settled(1.0)
            && ctx.input(|i|!i.pointer.any_down() && !i.pointer.any_pressed() && i.raw.hovered_files.is_empty())
    }

    /// 慢帧日志用：当前页与展开状态。
    pub fn debug_state(&self) -> (usize, bool) {
        (self.page, self.open)
    }

    pub fn is_editing(&self) -> bool {
        (self.editing_home() && self.desk.view==crate::capsule_desk::View::Home) ||
        (self.desk.view==crate::capsule_desk::View::Agent && self.desk.composer.is_some() && self.desk.sending.is_none()) || self.adding || self.editing.is_some() || self.todo_choosing || self.task_dialog.is_some() || self.calendar.draft.is_some() || self.settings_editing
    }

    pub fn foreground_changed(&mut self,ctx:&egui::Context) {
        self.avoidance_foreground_changed=true;
        if ctx.viewport(|viewport|viewport.ime_owns_keys) {return;}
        self.hover_lock=!self.hold_open;
        if self.adding && self.buf.trim().is_empty(){self.cancel_edit();}
    }









    fn island_lyrics_active(&self)->bool {
        if self.side() {return false;}
        self.settings.island_lyrics && self.settings.visible_pages[0] && self.media.is_music() && (self.media.playing || (!self.active_only() && !self.media.status_known()))
            && !self.browser_minimal_active
    }
    fn lyric_owns_portrait(&self) -> bool {
        self.compact_notices() && self.dabai.peek.is_none()
            && self.resident.target.x[bar::MUSIC].is_some()
            && self.resident.target.x[bar::PET].is_none()
    }

    pub(crate) fn compact_notices(&self)->bool {
        self.island_lyrics_active()&&!self.open&&!self.notice.as_ref().is_some_and(|a|a.meeting.is_some() || a.hud()==Some(crate::extras::SystemHud::Music))
    }

    /// 换句、分段和展开高亮共用时间调整；正数延后，负数提前。
    pub(crate) fn lyric_position(&self)->f32 {
        let position = self.ly.line_anchor.map_or(self.media.position, |(time, _)| time);
        (position - self.settings.lyric_delay_ms as f64 / 1000.0) as f32
    }

    /// Read-only duration for the current recording. Never mutate SMTC
    /// capabilities, the lyric cache key or the player's seek bounds.
    pub(crate) fn music_duration_hint(&self) -> Option<f64> {
        if self.media.duration.is_finite() && self.media.duration > 0. {
            return Some(self.media.duration);
        }
        if self.lyric_fallback().is_none() || !lyric_key_matches(&self.ly.key, &self.media) {
            return None;
        }
        self.ly.recording_seconds
            .or_else(|| self.ly.lyrics.as_ref()?.recording_seconds)
            .filter(|s| (1.0..=86400.).contains(s))
    }

    pub(crate) fn lyric_fallback(&self) -> Option<crate::smtc::LyricFallback> {
        self.media.published.and_then(|flags| flags.lyric_fallback)
    }

    pub(crate) fn waiting_for_lyric_line(&self) -> bool {
        self.lyric_fallback() == Some(crate::smtc::LyricFallback::AwaitingLine)
            && self.ly.line_anchor.is_none()
    }

    /// 当前歌曲没有进度采样且备用读取不可用时，岛上显示歌名。
    pub(crate) fn music_lyrics_limited(&self)->bool {
        self.media.published.is_some_and(|p| p.lyric_fallback.is_none()) && !self.media.has_timeline()
    }

    fn current_island_lyrics(&self) -> Option<(&lyrics::Lyrics, Option<usize>)> {
        if !self.island_lyrics_active() || self.music_lyrics_limited() || self.waiting_for_lyric_line(){return None;}
        if !lyric_key_matches(&self.ly.key,&self.media) {return None;}
        let lyrics = self.ly.lyrics.as_ref().filter(|lyrics| lyrics.synced)?;
        Some((lyrics, lyrics.index_at(self.lyric_position())))
    }

    #[cfg(test)]
    pub(crate) fn island_lyric(&self) -> Option<(usize,&str)> {
        let (lyrics, index) = self.current_island_lyrics()?;
        let index = index?;
        let text=lyrics.lines.get(index)?.text.trim();
        (!text.is_empty()).then_some((index,text))
    }

    pub(crate) fn resident_lyric_line(&self, ctx: &egui::Context) -> crate::resident_lyric::Line {
        use crate::resident_lyric::Line;
        // Some players report playback in discrete ticks. Between reports the lettering
        // keeps moving, while line selection and seeking still use the player's position.
        let between_reports = if self.media.sampled_at.is_none() && self.ly.line_anchor.is_none() {
            (self.t - self.media_anchor.2).max(0.0) as f32
        } else { 0.0 };
        if let Some((lyrics, index)) = self.current_island_lyrics() {
            if let Some((i, line)) = index.map(|i| (i, &lyrics.lines[i])).filter(|(_, l)| !l.text.trim().is_empty()) {
                let end = lyrics.lines.get(i + 1).map_or_else(|| self.music_duration_hint().unwrap_or(0.) as f32, |next| next.t);
                let elapsed = self.lyric_position() - line.t + between_reports;
                return Line::layout(ctx, line.text.trim(), theme::WHITE, elapsed, (end > line.t).then_some(end - line.t));
            }
            if lyrics.lines.iter().any(|line| !line.text.trim().is_empty()) {
                let label = if index.is_none() { crate::tr!("前奏", "Intro") } else { crate::tr!("间奏", "Interlude") };
                return Line::layout(ctx, label, theme::GRAY, 0.0, None);
            }
        }
        // A player without a timeline may still provide a title for an entire stream.
        Line::layout(ctx, self.media.title.trim(), theme::WHITE, self.media.position as f32 + between_reports, None)
    }

    pub(crate) fn effective_minimal(&self) -> bool {
        self.position_drag.is_none() && self.dabai.peek.is_none() && !self.download_banner()
            && !matches!(self.strip_wake, Some(StripWake::Restoring | StripWake::Resident))
            && (self.settings.minimal || self.browser_minimal_active || self.dabai.hidden
                || self.active_only() && !self.settings.pet && !self.pomo.running && !self.media.playing && self.resident_session_title().is_none() && self.transfer_idle())
    }

    /// Gate pointer-driven expansion until the resident capsule is visible and
    /// the pointer has begun a fresh dwell on it. No preference is modified.
    fn wait_for_resident(&mut self, ctx: &egui::Context, inside: bool, click: bool, t: f64) -> bool {
        if self.open { return false; }
        if !inside || self.hover_lock || self.notice.is_some() || self.dabai.peek.is_some()
            || self.position_drag.is_some() || self.drag_hot || self.notification_bell().is_some()
            || self.island_lyrics_active() && !self.side() {
            self.strip_wake = None;
            return false;
        }
        if self.effective_minimal() {
            if self.dabai.hidden && self.settings.dabai.click_only && !click {
                self.strip_wake = None;
                return true;
            }
            let since = match self.strip_wake {
                Some(StripWake::Contact(at)) => at,
                _ => t,
            };
            if !click && t - since < STRIP_CONTACT {
                self.strip_wake = Some(StripWake::Contact(since));
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(STRIP_CONTACT - (t - since)));
                return true;
            }
            self.strip_wake = Some(StripWake::Restoring);
            self.dabai.hidden = false;
            self.dabai.last_touch = Some(t);
            self.hover_since = None;
        }
        if matches!(self.strip_wake, Some(StripWake::Restoring)) {
            let (w, h) = self.base_size();
            if (self.w.pos - w).abs() > (w * 0.06).max(1.0)
                || (self.h.pos - h).abs() > (h * 0.06).max(1.0) {
                ctx.request_repaint();
                return true;
            }
            self.strip_wake = Some(StripWake::Resident);
            self.hover_since = None;
        }
        false
    }
    pub(crate) fn pet_enabled(&self)->bool {self.settings.pet && !self.effective_minimal() && !self.side()}
    /// Leave room for the round end cap beside the 15-column face.
    pub(crate) fn pet_space(&self)->f32 {if self.settings.pet && !self.effective_minimal(){50.0}else{0.0}}
    fn notice_pet_center(&self) -> f32 { (self.pet_space() - 22.).max(0.) }
    // The face has 10 rows at an integral 3 px pitch. Reserve breathing room
    // around its complete grid, including transient stars and headphones.
    fn capsule_height(&self)->f32 {
        if self.settings.pet && !self.side() {BAR_H+6.}else{BAR_H}
    }
    fn base_size(&self) -> (f32, f32) {
        if !self.open && self.dabai.peek.is_some(){return crate::desk_ui::MESSAGE_BANNER;}
        if self.download_banner(){return (210.,BAR_H);}
        if !self.compact_notices()&&!self.open {
            if let Some(a)=&self.notice {let (width,height)=self.notice_size(a);return (width+self.pet_space(),if height==BAR_H{self.capsule_height()}else{height});}
        }
        if self.side() {
            // 左右停靠：竖向胶囊（通知仍是贴边滑出的横向卡片，见上）。
            return self.side_base_size(self.effective_minimal()&&self.notification_bell().is_none());
        }
        if !self.island_lyrics_active() && self.effective_minimal() && self.notification_bell().is_none() {
            (BAR_W_MIN, BAR_H_MIN)
        } else {
            (self.resident.target.width.min(self.resident_limit())+self.festival_margin(), self.capsule_height())
        }
    }

    /// 常驻区比展开面板还宽时（比如开了综合监测），展开、收起途中岛宽会先窄于常驻内容。
    /// 这时常驻内容跟着岛宽一起等比收拢，而不是被岛的边缘直接切掉。
    fn resident_squeeze(&self)->f32 {
        if self.side()||self.notice.is_some() {return 1.0;}
        let content=self.resident.target.width.min(self.resident_limit());
        (self.w.pos/content.max(1.0)).clamp(0.5,1.0)
    }

    pub(crate) fn resident_fit(&self) -> f32 {
        (self.resident_limit() / self.resident.target.width).min(1.0) * self.resident_squeeze()
    }

    pub fn requested_horizontal_width(&self) -> f32 {
        // Size the native backing before the pointer arrives. The extra space to
        // the right of this anchor belongs to notifications and cannot hold a left endcap.
        let row = (self.resident.target.width+if self.new_year(){72.}else{0.}).min(MAX_RESIDENT_ROW);
        let with_hover = row * SWELL.0 + 2.0 * RESIDENT_MARGIN;
        // At the far end of a saved offset the legacy anchor can overhang the
        // work area. Grow into its wide placement before a hover at that edge.
        let clipped_anchor = self.horizontal_width <= WIN_W
            && self.screen.is_some_and(|screen| screen.width() > WIN_W)
            && self.horizontal_body_limit() < with_hover;
        let home = if self.open && !self.side() && self.desk.view == crate::capsule_desk::View::Home {
            self.preferred_home_width() + self.home_edge_space()
        } else { 0. };
        home.max(with_hover).max(if clipped_anchor { WIN_W + 1. } else { WIN_W })
    }

    fn horizontal_body_limit(&self) -> f32 {
        let span = self.horizontal_width;
        self.screen.map_or(span, |screen| screen.right().min(span) - screen.left().max(0.)).max(1.)
    }

    /// 0 = 药丸，1 = 完整面板（展开时可略超过 1）。
    #[cfg(test)]
    pub(crate) fn current_width(&self) -> f32 { self.w.pos+self.notice_width.pos }

    pub fn progress(&self) -> f32 {
        let (bw, bh) = self.base_size();
        // 左右停靠时面板沿水平方向从边缘滑出，用宽度衡量展开程度。
        if self.side() {return (self.w.pos - bw) / (PW - bw).max(1.0);}
        (self.h.pos - bh) / (self.page_height.pos - bh).max(1.0)
    }

    pub fn cancel_page_scroll(&mut self) {
        self.page_scroll_area=None;
    }

    fn active_page_shortcut_colors(&self) -> Option<&std::collections::BTreeMap<String, [u8; 3]>> {
        { None }
    }

    fn page_shortcuts_enabled(&self) -> bool {
        self.settings.show_page_shortcuts
            && self.active_page_shortcut_colors().is_some()
            && self.navigation_pages().nth(1).is_some()
    }

    fn home_edge_space(&self) -> f32 {
        if self.unread_count()>0 {12. + UNREAD_GAP + UNREAD_W} else {12.}
    }

    pub(crate) fn expanded_width(&self) -> f32 {
        if self.desk.view!=crate::capsule_desk::View::Home || self.side() || self.desk.overflow {return PW;}
        self.preferred_home_width().min((self.horizontal_body_limit() - self.home_edge_space()).max(200.))
    }

    pub(crate) fn expanded_height(&self)->f32 {
        if self.desk.overflow{return 206.0;}
        if let Some((view,height,until))=self.desk.clearing_surface {
            if view==self.desk.view && self.t<until && self.settings.dabai.atmosphere.edge_particles &&
                match view {
                    crate::capsule_desk::View::Messages=>self.desk.inbox.is_empty(),
                    crate::capsule_desk::View::Agent=>self.desk.replies.is_empty() && self.desk.approvals.is_empty() && !self.desk.setup,
                    _=>false,
                } {return height;}
        }
        if self.desk.view!=crate::capsule_desk::View::Original{return self.desk.height().max(206.);}
        self.page_content_height().max(176.) + crate::desk_ui::HEADER
    }

    fn page_content_height(&self)->f32 {
        if self.page==PERFORMANCE_PAGE {self.performance_card_height()}else if self.page==BLUETOOTH_PAGE {194.0}else if self.page==CALENDAR_PAGE {CALENDAR_H}else if self.page==WEATHER_PAGE {WEATHER_H}else if self.page==PAYROLL_PAGE{169.0}else if self.page==6{176.0}else if self.page==5&&self.mail.open_uid.is_some(){236.0}else{PH}
    }

    // ---------------------------------------------------------------
    // 每帧入口
    // ---------------------------------------------------------------
    pub fn frame(&mut self, ui: &mut egui::Ui, win: Rect, env: &Env) -> FrameOut {
        let ctx = ui.ctx().clone();
        let (dt, elapsed) = self.advance_frame(env, win, &ctx);
        let mut cmds = Vec::new();

        self.poll_mcp(env);
        self.tick(env, dt, elapsed, &ctx);
        self.schedule_expression(env);
        self.sync_device(env);
        self.update_mail_code_alerts(env);
        self.tick_alerts();
        self.dabai.colors=crate::settings_theme::windows_colors(&ctx);
        self.tick_desk(&ctx, env);
        self.animate_notice();
        self.update_media(env, &ctx);
        self.observe_faces(env, &ctx);
        self.prepare_idle_fold(&ctx, win, env);
        let resident_day = self.plan_resident_row(&ctx, env);

        // 胶囊皮肤悬浮在屏幕顶边下方。
        let canvas_win = win;
        let win = win.translate(self.pull.local_offset(self.dock()));
        let pill = self.settings.island_shape==model::IslandShape::Pill;
        let top = win.top() + if pill && !self.dabai.hidden { PILL_GAP } else { 0.0 };
        let bottom=self.dock()==model::Dock::Bottom;
        let orient=|r:Rect| if bottom {
            let axis=win.top()+win.bottom();
            Rect::from_min_max(Pos2::new(r.left(),axis-r.bottom()),Pos2::new(r.right(),axis-r.top()))
        }else{r};
        let side = self.side();
        let dock = self.dock();

        // ---------- 输入：拖放 ----------
        let hovering_files = self.accept_shelf_drag(&ctx);

        // ---------- 输入：悬停 ----------
        let p_prev = self.progress();
        let raw_panel=self.island_rect(win,self.w.pos,self.h.pos);
        let (offset,badge,notice)=self.bar_parts(win,raw_panel);
        let cx=win.center().x+offset.x;
        let hit = self.resident_hit_region(win, offset);
        // Observe the existing resident surface, preserving short taps and the pet's press.
        // An overlay widget would steal the individual buttons' events.
        let primary = egui::PointerButton::Primary;
        let resident_interactive = !self.open && p_prev < 0.08 && !self.effective_minimal() && !env.screen_locked
            && self.notice.is_none() && self.hud_alpha < 0.01 && self.dabai.peek.is_none()
            && !self.dabai.hidden && !env.fullscreen_hidden && !self.drag_hot && self.position_drag.is_none();
        let sorting = self.handle_resident_sort(&ctx, env, raw_panel.translate(offset), resident_interactive);
        // Only a press that starts on the strip may acquire it. Preserve short taps and Alt sorting.
        let strip_grip = !self.open && self.effective_minimal() && self.notice.is_none()
            && self.notification_bell().is_none() && self.dabai.peek.is_none()
            && !env.screen_locked && !env.fullscreen_hidden && !self.drag_hot && !env.resident_alt_down;
        if !sorting && (resident_interactive || strip_grip)
            && ctx.input(|i| i.pointer.button_pressed(primary)) {
            self.resident_press = ctx.input(|i|i.pointer.press_origin())
                .filter(|p|raw_panel.translate(offset).contains(*p)).zip(env.screen);
        }
        let primary_down = env.primary_down.unwrap_or_else(|| ctx.input(|i| i.pointer.primary_down()));
        if !primary_down || env.screen_locked || env.fullscreen_hidden || env.cancel_position_drag {
            self.resident_press = None;
        }
        if let Some((start, screen)) = self.resident_press {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
            if env.cursor.is_some_and(|p|p.distance_sq(start) >= 36.0) {
                self.start_position_drag(start,screen);
            }
        }
        if !self.open {
            self.dabai.hover_tab=if self.position_drag.is_none() && self.notice.is_none() && self.dabai.peek.is_none() && !self.dabai.hidden{
                env.cursor.filter(|p|hit.contains(*p)).and_then(|p|self.resident_target(p,raw_panel.translate(offset))
                    .or_else(||self.settings.dabai.home_enabled.then_some((crate::dabai::Tab::Home,None))))
            }else{None};
        }
        let page_before=self.page;
        let previous_menu=self.shelf_menu_rect.take();
        let inside = env.cursor.is_some_and(|c| hit.contains(c) || previous_menu.is_some_and(|r|r.contains(c)));
        if inside && self.open && self.reveal>0.92 && self.desk.view==crate::capsule_desk::View::Messages {
            if let Some(id)=self.desk.selected{
                if self.desk.message_focus==Some(id){self.desk.message_focus=None;}
                if let Some(m)=self.desk.inbox.iter_mut().find(|m|m.id==id){m.unread=false;}
            }
        }
        let by_key=self.keyboard_open(env,inside);
        let can_keep_hover = !env.pass_input && !sorting && !env.fullscreen_hidden && !env.screen_locked && self.position_drag.is_none();
        if !can_keep_hover || !self.open && !self.hover_lock {
            self.hover_open_area = None;
        }
        let cursor_from_center = env.cursor.map(|c| c - win.center().to_vec2());
        let opening_area_hovered = self.hover_open_area.zip(cursor_from_center)
            .is_some_and(|(area, cursor)| area.contains(cursor));
        self.page_scroll_area=self.page_scroll_area.filter(|area|self.open && !self.hover_lock
            && !env.fullscreen_hidden && !env.screen_locked && env.cursor.is_some_and(|c|area.contains(c))
            && !ctx.input(|i|i.pointer.any_pressed() || i.key_pressed(egui::Key::Escape)));
        let pet_id=if side {"dabai-side-pet"} else {"dabai-pet-touch"};
        let pet_target=(!sorting && !self.open && !self.effective_minimal() && self.settings.pet && self.notice.is_none() && self.dabai.peek.is_none()
            && !env.screen_locked && !env.fullscreen_hidden && self.position_drag.is_none())
            .then(||ctx.read_response(egui::Id::new(("card",true,pet_id)))).flatten().map(|r|r.rect);
        let over_pet=!self.download_banner() && pet_target.zip(env.cursor).is_some_and(|(r,p)|r.contains(p));
        if over_pet && self.settings.dabai.home_enabled {
            self.dabai.hover_tab=Some((crate::dabai::Tab::Home,None));
        }
        let gesture_motion = bar::animations_enabled() && ctx.style().animation_time > 0.0;
        let face_surface = if self.open && self.desk.view == crate::capsule_desk::View::Home && !self.desk.overflow {
            ctx.read_response(egui::Id::new(("card-drag",true,"home-dabai"))).map(|r|(crate::dabai_gestures::Surface::Home,r.rect))
        } else if self.open && self.desk.view == crate::capsule_desk::View::Original && self.page == PAYROLL_PAGE && !self.desk.overflow {
            ctx.read_response(egui::Id::new(("card",true,"payroll-dabai"))).map(|r|(crate::dabai_gestures::Surface::Payroll,r.rect))
        } else { pet_target.map(|r|(crate::dabai_gestures::Surface::Resident,r)) };
        let can_sense = gesture_motion && !env.screen_locked && !env.fullscreen_hidden && self.position_drag.is_none()
            && self.drag_glide.is_none() && !self.pull.settling() && !self.drag_hot && self.notice.is_none()
            && self.hud_alpha < 0.01 && self.dabai.peek.is_none();
        if !gesture_motion {
            self.dabai.gestures.reduce_motion();
        } else if let Some((surface,rect)) = face_surface.filter(|(_,r)| can_sense && r.is_positive()) {
            self.dabai.gestures.observe(env.t,surface,rect,env.cursor,env.desktop_cursor,ctx.pixels_per_point(),
                primary_down || ctx.input(|i| i.pointer.any_down()));
        } else {
            self.dabai.gestures.suspend();
        }
        // Keep the target of the original press. Moving six points transfers ownership to
        // positioning, while a short press/release remains a greeting even if the resident
        // row or its clipped egui response was rebuilt between those two frames.
        if ctx.input(|i|i.pointer.button_pressed(primary)) {
            self.resident_pet_press=env.cursor.filter(|_|over_pet);
        }
        if self.resident_pet_press.zip(env.cursor).is_some_and(|(a,b)|a.distance_sq(b)>=36.0)
            || pet_target.is_none() {self.resident_pet_press=None;}
        if self.resident_pet_press.is_some(){ self.dabai.pet_gesture_until=env.t+2.0; }
        let pet_tapped=ctx.input(|i|i.pointer.button_released(primary)) && self.resident_pet_press.take().is_some()
            && over_pet && ctx.input(|i|i.pointer.button_clicked(primary));
        let open_home=pet_tapped && self.settings.dabai.home_enabled;
        if pet_tapped {
            self.touch_dabai(crate::dabai_gestures::paired_tap(&ctx,egui::Id::new(("card",true,pet_id))));
        }
        let pet_handling_tap=over_pet && env.t<self.dabai.pet_gesture_until;
        let over_music = !self.open && !sorting && self.notice.is_none() && env.cursor.is_some_and(|p|
            ctx.read_response(egui::Id::new(("card",true,"resident-music-open")))
                .is_some_and(|r|r.interact_rect.contains(p)));
        let page_hover=inside && !pet_handling_tap && !over_music || self.page_scroll_area.is_some();
        // 展开时，穿过面板到通知图标之间的空隙也算悬停；按钮仍只在图标本身响应点击。
        let on_notice = self.over_attached_item(env.cursor, hit, badge, notice);
        if !inside && !opening_area_hovered { self.hover_lock = false; }
        let received_input = ctx.input(|i| !i.events.is_empty());
        if received_input || env.cursor != self.last_cursor {
            if received_input || inside || hovering_files { self.last_input = env.t; }
            self.last_cursor = env.cursor;
        }
        self.handle_page_input(&ctx, env, inside, page_hover, self.content_origin(win) + offset + Vec2::new(0., crate::desk_ui::HEADER));
        let volume_dragging=self.music_volume_open && ctx.is_being_dragged(egui::Id::new(("card-drag",true,"m-volume-track")));
        if opening_area_hovered && !page_hover && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.hover_lock = true;
        }
        let hover_wants_open = !self.download_link() && can_keep_hover && (self.open || !primary_down)
            && (page_hover || self.open && opening_area_hovered) && !self.hover_lock && (self.dabai.peek.is_none() || self.open)
            && (self.compact_notices() || self.notice.is_none() || self.open);
        if self.editing_home() && (env.screen_locked || env.fullscreen_hidden || self.desk.view!=crate::capsule_desk::View::Home || self.settings_open) {self.finish_layout(false);}
        let want = by_key || self.hold_open || hover_wants_open || self.open && on_notice || (self.open && self.t<self.forced_open_until) || self.drag_hot || volume_dragging || (self.is_editing() && self.open);
        let was_open = self.open;
        self.idle_edge(&ctx,inside,env.t,self.drag_hot);
        let grip_press=self.effective_minimal()&&self.resident_press.is_some()&&inside&&ctx.input(|i|i.pointer.primary_pressed());
        let capsule_click=!sorting && !self.open && inside && !over_music && !over_pet && self.notice.is_none() && self.dabai.peek.is_none()
            && self.position_drag.is_none() && ctx.input(|i|i.pointer.button_clicked(egui::PointerButton::Primary));
        if !inside || !can_keep_hover || self.open || self.drag_hot || !self.settings.dabai.home_enabled {
            self.strip_home_anchor=None;
        } else if self.effective_minimal() && self.strip_wake.is_none() {
            self.strip_home_anchor=env.cursor;
        }
        if let Some((anchor,cursor))=self.strip_home_anchor.zip(env.cursor) {
            if anchor.distance_sq(cursor)>36. { self.strip_home_anchor=None; }
            else if self.notice.is_none() && self.dabai.peek.is_none() { self.dabai.hover_tab=Some((crate::dabai::Tab::Home,None)); }
        }
        let waking = self.wait_for_resident(&ctx, (inside || by_key) && can_keep_hover, by_key || grip_press || capsule_click, env.t);
        let explicit_open = by_key && !waking || !env.pass_input && !self.download_link() && !self.hover_lock && (open_home || capsule_click && self.strip_wake.is_none());
        if explicit_open { self.hover_lock = false; }
        let want = !sorting && (explicit_open || self.resident_press.is_none() && want && (!waking || self.drag_hot || self.hold_open));
        let tracking = !self.open && want && hover_wants_open && !explicit_open && !waking && !self.drag_hot;
        if let Some(cursor) = env.cursor.filter(|_| tracking) {
            // Compare with the first sample, so even a slow sweep across the row restarts the dwell.
            if self.hover_since.is_none() || self.hover_anchor.is_none_or(|(anchor, pet)| {
                anchor.distance_sq(cursor) > HOVER_SLOP * HOVER_SLOP || pet != over_pet
            }) {
                self.hover_anchor = Some((cursor, over_pet));
                self.hover_since = Some(env.t);
            }
        } else {
            self.hover_anchor = None;
        }
        let intent = if tracking || matches!(self.strip_wake, Some(StripWake::Resident)) {
            f64::from(self.settings.dabai.dwell.clamp(0.1, 2.0))
        } else { AUXILIARY_HOVER_DELAY };
        self.morph(want, inside, env.t, dt, intent, explicit_open);
        if (open_home || by_key && !was_open && self.settings.dabai.home_enabled) && self.open {
            self.choose_tab(&crate::dabai::Tab::Home);
        }
        if self.position_drag.is_some() && (!bar::animations_enabled() || ctx.style().animation_time<=0.0) {
            self.w.snap(self.w.target);
            self.h.snap(self.h.target);
        }
        if was_open && !self.open { self.strip_wake = None; }
        if self.open {self.dabai.hidden=false;self.dabai.last_touch=Some(env.t);}
        // 长条收窄后仍认原来的悬停位置，实际点击和滚轮继续按展开面板命中。
        if can_keep_hover && !was_open && self.open && hover_wants_open && !self.drag_hot {
            self.hover_open_area = Some(hit.translate(-win.center().to_vec2()));
        }
        self.update_shelf_departure(self.open && want, dt);
        self.hold_slot=ctx.animate_bool_with_time(egui::Id::new("hold-open-slot"),self.shows_hold_open(),0.18);

        // ---------- 绘制 ----------
        let p = self.progress();
        let (sx, sy) = self.drag_scale();
        // 拿起放大不能超出透明画布，否则两端会被切掉。
        let (max_w, max_h) = if side {(crate::side_dock::SIDE_W, crate::side_dock::SIDE_H)} else {(win.width(), WIN_H)};
        let (w, h) = ((self.w.pos * sx).min((max_w - 24.0).max(self.w.pos)), (self.h.pos * sy).min((max_h - 24.0).max(self.h.pos)));
        let panel = self.island_rect(win, w, h);
        let (offset,messenger_rect,notice_rect)=self.bar_parts(win,panel);
        let panel=panel.translate(offset);
        let cx=panel.center().x;
        self.update_pet(env, cx, panel.top(), elapsed);
        let appear=self.messenger_appear();
        let (outside_badge, notice_shape, body) = self.shared_bubble(panel, messenger_rect, notice_rect);
        let painter = ui.painter_at(ui.max_rect().expand(40.));
        let pc = anim::clamp01(p);
        let feather = 1. / ctx.pixels_per_point();
        let minimal_strip = self.effective_minimal() && !self.island_lyrics_active() && self.notice.is_none() && self.notification_bell().is_none();
        let minimal_pill = minimal_strip && pc < 0.02;
        let strip_settled = minimal_pill && !self.open && !env.screen_locked
            && panel.width().min(panel.height()) <= BAR_H_MIN + 1.
            && panel.width().max(panel.height()) <= BAR_W_MIN + 2.;
        use crate::activity_indicators::Form;
        let form=if minimal_pill {Form::Strip} else if pc>=0.5 {Form::Card} else {Form::Capsule};
        let source_amount=match form {
            Form::Strip=>0.0, Form::Capsule=>self.messenger_stack_appear(), Form::Card=>appear,
        };
        let quiet=env.screen_locked || env.fullscreen_hidden;
        let notify=self.settings.notifications && !quiet;
        let show_sources=notify && source_amount>=0.045;
        let message_sources=if show_sources {self.desk.unread_sources()} else {Vec::new()};
        let unread=notify && self.settings.dabai.unread_light && if show_sources {!message_sources.is_empty()}
            else {self.desk.inbox.iter().any(|message|message.unread && !message.quiet)};
        let privacy=if quiet {0} else {self.dabai.privacy.bits.load(std::sync::atomic::Ordering::Acquire) & self.settings.dabai.privacy_mask()};
        // The transparent canvas extends past the anchor window on wide desktops. Constrain
        // the attachments to actual drawable pixels and to the selected monitor in local points.
        let available=ui.clip_rect().intersect(self.screen.unwrap_or(ui.max_rect()));
        let occupied=messenger_rect.map_or(body,|badge|body.union(badge));
        let (privacy,intro)=self.dabai.privacy.intro.update(ui,privacy,self.t,quiet);
        let mut indicators=crate::activity_indicators::arrange(panel,occupied,available,dock,form,unread,privacy,source_amount,message_sources.len(),intro);
        self.dabai.privacy.intro.apply(&mut indicators,self.t);
        let sources=&indicators.sources;
        self.indicator_hover_areas=indicators.hover_areas(panel);
        let flare = if minimal_pill || pill { 0.0 } else { lerp(5.0, FLARE, pc) };
        let k = (w / PW).clamp(0.3, 1.1);
        let pill = pill || self.floating_lens();
        let radius = if pill {
            let endcap=body.width().min(body.height())*0.5;
            lerp(endcap,endcap.min(21.),pc)
        } else if minimal_pill { BAR_H_MIN / 2.0 } else { lerp(12.5, RAD * k.min(1.0) * 2.0 / 3.0, pc) };
        let tension=if bar::animations_enabled() && !strip_settled {
            let speed=(self.h.vel.abs()/1150.).min(1.);
            speed*3.5+crate::visual::recoil(pc,self.h.vel,0.8)*5.5
        }else{0.};
        let radius=(radius+tension).min(body.size().min_elem()*0.5);
        let flare_h = lerp(8.0, FLARE_H, pc)+tension*0.38;
        let thick = glass::thickness(PH);
        let native_liquid = self.effective_skin() == model::Skin::Liquid && !self.glassy();
        let glass_skin = self.effective_skin().is_glass() && !self.glassy() || native_liquid;
        let native_blur = glass_skin && !native_liquid && self.settings.glass_blur;
        let layer = painter.layer_id();
        let palette = self.island_palette();
        crate::settings_theme::bind_actions(&ctx,self.dabai.colors,!palette.is_some_and(|colors|crate::skin_paint::light_surface(&colors)));
        // 换色时跳过的图形范围（岛体底色、阴影、吉祥物）。
        let mut keep_colors:Vec<(usize,usize)>=Vec::new();
        // 毛玻璃：真实模糊下保留柔和投影增加层次；无模糊时阴影再减淡一些，保持轻盈。
        let skin_shadow = if !self.effective_skin().is_glass() {1.0} else if env.glass_blur {0.75} else {0.7};
        #[cfg(all(windows, feature = "sdk-material"))]
        let skin_shadow = self.material_appearance.shadow.unwrap_or(skin_shadow);
        let strand = if self.effective_skin() == model::Skin::Liquid && (self.position_drag.is_some() || self.pull.settling()) {
            let gap = match dock {
                model::Dock::Top => body.top() - canvas_win.top(),
                model::Dock::Bottom => canvas_win.bottom() - body.bottom(),
                model::Dock::Left => body.left() - canvas_win.left(),
                model::Dock::Right => canvas_win.right() - body.right(),
            };
            let anchor=self.position_drag.as_ref().zip(env.screen).map_or(0.0,|(drag,screen)|{
                // The foot is fixed on the desktop even when the along-edge spring lags the hand.
                let (span,center,face,extent)=if side {(screen.height(),screen.center().y,body.center().y,crate::side_dock::SIDE_HALF_EXTENT)}
                    else {(screen.width(),screen.center().x,body.center().x,crate::display_layout::horizontal_half_extent(self.horizontal_width))};
                center+(span/2.0-extent).max(0.0)*drag.original.1 as f32/model::ISLAND_OFFSET_MAX as f32-face
            });
            self.pull.strand(dock, body, gap, anchor)
        } else { None };
        if let Some(neck) = &strand {
            let fill = self.glass_fill();
            #[cfg(all(windows, feature = "sdk-material"))]
            let fill = if self.glassy() {self.material_glass_fill(44)} else {fill};
            neck.paint(&painter,fill,paint::alpha(self.glass_rim(),0.7));
        }
        let shadow_k = glass::shadow_alpha(0.0, thick) / 0.12 * skin_shadow;
        self.draw_surface(&painter, body, outside_badge, flare, flare_h, radius, pill, pc, shadow_k, feather, glass_skin, env);
        if !self.glassy() {
            for source in sources {
                self.paint_body(&painter, source.bounds, 0., 0., source.bounds.width() * 0.5, feather, true);
            }
        }
        #[cfg(all(windows, feature = "sdk-material"))]
        let material_layer = env.material_active.then(|| {
            let radius=if pill {radius.min(body.width().min(body.height())*0.5)} else {radius};
            let notch=(!pill).then_some((flare,flare_h));
            let fallback = if self.glassy() {
                // If this frame loses its capture after layout, the plate must suit
                // the ink already chosen for it. It is replaced on a successful draw.
                let (fill, rim) = if self.effective_skin() == model::Skin::Liquid {
                    (self.glass_fill(), self.glass_rim())
                } else {
                    (Color32::from_black_alpha(33), Color32::from_white_alpha(80))
                };
                let plate = |rect, radius: f32| egui::Shape::Rect(egui::epaint::RectShape::new(
                    rect, radius, fill, egui::Stroke::new(1., rim), egui::StrokeKind::Inside,
                ));
                let main = plate(body, radius);
                if sources.is_empty() { main } else {
                    egui::Shape::Vec(std::iter::once(main).chain(sources.iter().map(|s|
                        plate(s.bounds, s.bounds.width() * 0.5)
                    )).collect())
                }
            } else { egui::Shape::Noop };
            crate::material::Layer::reserve(&painter, ui.max_rect(), body, outside_badge, sources, radius, pc, notch, dock, self.music_artwork.as_ref(), fallback)
        });
        if !env.screen_locked && !env.fullscreen_hidden {
            if strip_settled && self.settings.dabai.atmosphere.strip_light {
                // A fixed dark core under opaque eyes is legible even when the material
                // samples the opposite side of a light/dark window boundary.
                painter.rect_filled(panel, panel.width().min(panel.height())*0.5,Color32::from_rgba_unmultiplied(7,10,17,211));
            }
            if strip_settled && self.module_on(FOCUS_PAGE) && self.notice.is_none() && self.dabai.peek.is_none() {
                crate::focus_bar::strip_progress(&painter,panel,side,&self.pomo,self.phase_secs(self.pomo.phase));
                if self.pomo.running {ctx.request_repaint_after(std::time::Duration::from_secs(1));}
            }
            self.paint_atmosphere(&painter,body,radius,env,strip_settled);
        }
        let mut strip_repaint=std::time::Duration::MAX;
        if strip_settled {
            // The slim handle needs a visible edge even over a matching desktop color.
            let light = env.backdrop.map_or(self.liquid_light, |rgb| glass::rel_luminance(rgb) > 0.20);
            let rim = if light { Color32::from_gray(41) } else { Color32::from_rgb(168,192,215) };
            let cap = panel.width().min(panel.height()) / 2.;
            if env.fullscreen_hidden {
                painter.rect_filled(panel, cap, if light { Color32::from_gray(223) } else { Color32::from_gray(65) });
            }
            painter.rect_stroke(panel, cap, egui::Stroke::new(1. / painter.pixels_per_point(), rim), egui::StrokeKind::Inside);
            if !env.fullscreen_hidden && self.settings.pet {
                strip_repaint=crate::dabai_face::strip_eyes(&painter,panel,env.cursor.or_else(||ctx.pointer_hover_pos()),side,self.t,
                    bar::animations_enabled() && ctx.style().animation_time>0.,if !self.settings.dabai.atmosphere.strip_light && self.glassy() && self.liquid_light {Color32::from_gray(28)}else{theme::WHITE});
            }
        }
        if !quiet && pill && self.effective_skin()==model::Skin::Classic && body.height().min(body.width())>12. && self.h.vel.abs()<=12. {
            crate::visual::edge(&painter,body,radius,self.settings.settings_theme.dark(self.dabai.colors.dark),0.48);
        }
        self.seams(&painter, body, flare, flare_h, radius);
        let center_guide=self.paint_center_rim(&painter, body, panel, flare, flare_h, radius, env.screen);
        let optical=!quiet && self.dabai.colors.contrast.is_none();
        let motion=bar::animations_enabled() && ctx.style().animation_time>0.;
        if optical && crate::visual::strip_can_glow(self.open,p,self.dabai.peek.is_some(),body) {
            let cursor=env.cursor.or_else(||ctx.pointer_hover_pos()).filter(|p|body.contains(*p));
            let dark=if self.effective_skin()==model::Skin::Liquid && self.glassy(){!self.liquid_light}
                else{self.settings.settings_theme.dark(self.dabai.colors.dark)};
            let accent=if self.new_year(){Color32::from_rgb(255,217,129)}else{self.dabai.colors.accent(dark)};
            crate::visual::bar_light(ui,&painter,body,cursor,accent,motion);
        }
        crate::visual::emission::configure(&ctx, optical && motion && self.settings.dabai.atmosphere.edge_particles);
        let content_from=crate::skin_paint::shape_count(&ctx,layer);

        // 内容只随形体「揭开」：不缩放，按面板裁剪，到 55% 才开始淡入
        let reveal = if self.open { smoothstep(0.50, 0.97, p) } else { smoothstep(0.55, 0.92, p) };
        self.reveal = reveal;
        let mut origin = self.content_origin(win)+offset;
        if bottom {origin.y=panel.top();}
        let clip = panel.intersect(win);
        let mut face_pointer = crate::dabai_gestures::FramePointer::new(
            env.cursor.or_else(|| ctx.pointer_hover_pos()).filter(|_| !env.screen_locked && !env.fullscreen_hidden)
        );
        if strip_settled && self.settings.pet {
            face_pointer.watch.set(env.cursor.or_else(||ctx.pointer_hover_pos()).filter(|_|!env.fullscreen_hidden && !env.screen_locked).map(|pos| GazeWatch::at(panel,pos)));
        }
        face_pointer.sense_gestures = can_sense && face_surface.is_some();
        face_pointer.face_visible = !env.screen_locked && !env.fullscreen_hidden && (!minimal_pill || self.open);
        let mut base = Card::new(ui, origin, clip);
        if sorting { base.live = false; }
        self.download_action(&base, panel, &mut cmds);
        base.face_pointer = Some(&face_pointer);
        self.cursor_local = env.cursor.map(|p| base.to_local(p));

        let (mut top_bar_notice, banner, restoring_lyrics) = self.notify_header(&base, panel, pc, minimal_pill, env, resident_day.as_ref(), &mut cmds);
        if let Some(visible) = notice_rect.and_then(|r| self.badge_action(ui, r)) { top_bar_notice = Some(visible); }
        if let Some(bounds) = messenger_rect {
            let first = crate::skin_paint::shape_count(&ctx,layer);
            self.expanded_reminders(ui, bounds, outside_badge.is_some(), env, &mut cmds);
            keep_colors.push((first, crate::skin_paint::shape_count(&ctx,layer)));
        }
        let detail_trigger=notice_rect.or_else(||self.notice.as_ref().filter(|a|!self.open && a.slim_reminder()).map(|_|panel));
        let notice_details=self.notice_details_rect(detail_trigger);
        if let Some(bounds)=notice_details {
            keep_colors.push(self.detail_card(ui,&painter,bounds,detail_trigger,shadow_k,glass_skin,&mut cmds));
        }
        let pet_alpha=self.pet_a*(1.0-smoothstep(0.0,0.3,pc));
        if side && !self.open && self.hud_notice.is_some() && self.dabai.peek.is_none() && self.pet_space() > 0.0 {
            // A vertical resident bar turns into a horizontal banner. Its face
            // belongs in the same leading slot as on the top and bottom docks.
            let face = base.shifted(panel.left()-origin.x, panel.center().y-origin.y-15.5).faded(self.hud_alpha);
            self.pet.dabai_face = self.face_index();
            self.pet.draw(&face, self.notice_pet_center(), self.t, palette);
        } else if !self.download_banner() && pet_alpha>0.004 && !minimal_pill && self.dabai.peek.is_none()
            && (!self.folding_residents() || self.resident.target.x[bar::PET].is_some())
            && !self.lyric_owns_portrait() {
            let y=(h.min(self.base_size().1)-BAR_H).max(0.0)/2.0;
            // 吉祥物跟随皮肤换色：浅色底上变成深色版本，保持清晰。
            let fit=if self.notice.is_some(){1.0}else{self.resident_fit()};
            let face_card=base.scaled(cx-origin.x,15.0,fit).shifted(0.0,y);
            let resident_x=cx-origin.x+self.resident.position(bar::PET);
            let pet_x=if !self.compact_notices() && !self.open && self.hud_notice.is_some(){
                lerp(resident_x,panel.left()-origin.x+self.notice_pet_center(),self.hud_alpha)
            }else{resident_x};
            if !self.open && self.notice.is_none(){
                let tap=face_card.hit(pet_x-22.0,1.0,44.0,28.0,"dabai-pet-touch").on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("轻点打招呼，双击抱心");
                self.face_proximity(env.cursor.is_some_and(|p|face_card.rect(pet_x-24.0,0.,48.,31.).expand(8.).contains(p)));
                if tap.clicked() && ctx.input(|i|i.key_pressed(egui::Key::Space)||i.key_pressed(egui::Key::Enter)){self.touch_dabai(false);}
            }
            self.pet.dabai_face = self.face_index();
            self.pet.draw(&face_card.faded(pet_alpha),pet_x,self.t,palette);
        }
        let previous_scroll=self.content_scroll.take();
        let mut page_transition=false;
        if reveal > 0.004 && !banner && !restoring_lyrics {
            let c = base.shifted(0.0, (1.0 - reveal) * -5.0).faded(reveal);
            let mut c = if reveal < 0.6 { c.ghost() } else { c };
            c.expanded_glass = Some(self.glassy());
            if self.drag_departing {
                self.drag_overlay(&c.ghost().faded(self.drag_a));
            } else if self.desk.view==crate::capsule_desk::View::Original && self.calendar.draft.is_some(){self.draw_calendar_editor(&c);}
            else if self.desk.view==crate::capsule_desk::View::Original && self.task_dialog.is_some(){self.draw_task_editor(&c);}
            else{page_transition=self.panel_body(&c, env, &mut cmds);}
            if matches!(self.desk.view,crate::capsule_desk::View::Original|crate::capsule_desk::View::Clipboard){self.draw_hold_open(&c);}
            if !self.toast_below {self.toast_layer(&c,106.0);}
        }
        // 岛下的确认提示使用独立裁剪区域，收起时跟随岛体下沿。
        let floating_toast=if self.toast_below && self.toast.is_some() {
            // 侧边停靠：提示出现在胶囊正下方，靠边时向内挪，保证完整显示。
            let toast_origin=if side {
                let center=if dock==model::Dock::Left {panel.center().x.max(win.left()+90.0)} else {panel.center().x.min(win.right()-90.0)};
                Pos2::new(center-PW/2.0,panel.top())
            } else {origin};
            self.toast_layer(&Card::new(ui,toast_origin,win),if bottom {-36.0}else{h+8.0})
        }else{None};
        if (self.adding||self.editing.is_some()) && reveal > 0.9 && self.page == 4 && self.page_e() > 0.25 {
            if self.desk.view==crate::capsule_desk::View::Original{self.input_field(ui, origin+Vec2::new(0.0,crate::desk_ui::HEADER), &mut cmds);}
        }

        if self.desk.view==crate::capsule_desk::View::Original && self.task_dialog.is_some() && reveal>0.9 {self.task_editor_inputs(ui,origin,&mut cmds);}
        if self.desk.view==crate::capsule_desk::View::Original && self.calendar.draft.is_some() && reveal>0.9 {self.calendar_editor_inputs(ui,origin,&mut cmds);}

        let from=crate::skin_paint::shape_count(&ctx,layer);
        self.paint_source_circles(ui,sources,&message_sources,palette.is_some_and(|p|p.ink[0]<128));
        crate::activity_indicators::paint_lights(ui,&painter,&indicators,self.settings.dabai.indicator_colors,
            env.cursor.or_else(||ctx.pointer_hover_pos()), self.dabai.colors.contrast.map(|colors|colors.text));
        keep_colors.push((from,crate::skin_paint::shape_count(&ctx,layer)));
        // ---------- 输出 ----------
        let rel = |r: Rect| r.translate(-canvas_win.min.to_vec2());
        let mut region = orient(self.painted_region(win, panel, top, cx, p));
        if let Some(neck) = &strand { region = region.union(neck.bounds().expand(1.0)); }
        // 拿起放大、甩动拉伸以及加深的投影都要留在窗口区域内，否则两端会被系统裁掉。
        if self.drag_lift.pos.abs()>0.005 || self.drag_stretch.pos.abs()>0.001 {region=region.union(panel.expand2(Vec2::new(18.0,22.0)));}
        if let Some(r)=center_guide {region=region.union(r);}
        if let Some(r)=messenger_rect{region=region.union(r.expand(5.0));}
        for rect in sources.iter().map(|s|s.bounds).chain(indicators.lights().map(|s|s.bounds)){region=region.union(rect.expand(2.0));}
        if let Some(rect)=notice_shape {region=region.union(rect.expand2(Vec2::new(12.0,8.0)));}
        if let Some(rect)=notice_details {region=region.union(rect.expand(12.0));}
        // 胶囊上方留空的那一小条也要在窗口区域内，阴影才不会被截断。
        if pill && bottom {region.max.y=win.bottom();} else if pill && !side {region.min.y=region.min.y.min(win.top());}
        // 浅色皮肤：把这一帧岛体内容统一换成皮肤配色。
        if let Some(colors)=palette {
            let end=crate::skin_paint::shape_count(&ctx,layer);
            let gaps=Self::theme_ranges(keep_colors,content_from,end);
            crate::skin_paint::recolor_layer(&ctx,layer,&gaps,&colors);
        }
        crate::visual::press_light::paint(&ctx,layer,content_from,panel,
            egui::Id::new((self.desk.view as u8,self.page())),
            env.cursor.or_else(||ctx.pointer_hover_pos()),
            optical && motion && self.open && reveal>0.99 && !sorting,
            palette.is_some_and(|colors|crate::skin_paint::light_surface(&colors)));
        // 原生裁剪还需包含悬停提示；只扩大绘制区域，保持桌面点击穿透。
        let mut tooltips=Vec::new();
        ctx.memory(|memory|{
            for layer in memory.areas().visible_layer_ids() {
                if layer.order==egui::Order::Tooltip {
                    if let Some(rect)=memory.area_rect(layer.id){region=region.union(rect.expand(12.0));tooltips.push(rect);}
                }
            }
        });
        // 原生模糊与窗口裁剪共用岛体和浮层的绘制轮廓。
        let outlines=||{
            let outline=|r:Rect,flare:f32,flare_h:f32,radius:f32| if pill {GlassShape::Round(rel(r),radius.min(r.height().min(r.width())*0.5))}
                else if dock!=model::Dock::Top {GlassShape::Docked{rect:rel(r),dock,flare,flare_h,radius}} else {GlassShape::Notch{rect:rel(r),flare,flare_h,radius}};
            let mut shapes=vec![outline(body,flare,flare_h,radius)];
            if let Some(neck) = &strand { shapes.push(GlassShape::Outline(neck.outline(canvas_win.min))); }
            // Inset the native blur mask under the painted edge to avoid a second aliased outline.
            for source in sources {
                let r=source.bounds.shrink(1./ui.ctx().pixels_per_point());
                if r.is_positive() {shapes.push(GlassShape::Round(rel(r),r.width()/2.));}
            }
            for r in indicators.lights().map(|s|s.bounds) {
                shapes.push(GlassShape::Round(rel(r),r.width()/2.));
            }
            if let Some(r)=outside_badge{shapes.push(GlassShape::Round(rel(r),r.width()/2.0));}
            if let Some(r)=notice_details {
                let radius=if self.hud_notice.as_ref().is_some_and(|a|a.meeting.is_some()){14.0}else{10.0};
                shapes.push(GlassShape::Round(rel(r),radius));
            }
            if let Some(r)=floating_toast {shapes.push(GlassShape::Round(rel(r),11.0));}
            shapes.extend(tooltips.iter().map(|r|GlassShape::Round(rel(*r),6.0)));
            shapes
        };
        // 常驻条两端的动画留白不能盖住相邻窗口按钮。
        let resident_clip=(!side && !self.open && !minimal_strip && pc<=0.1 && self.drag_lift.pos<0.001 && self.drag_stretch.pos.abs()<=0.001 && !self.drag_hot && self.position_drag.is_none() && !self.pull.settling()
            && self.w.settled(PW) && self.h.settled(self.expanded_height()) && center_guide.is_none() && self.shelf_menu_rect.is_none()).then(&outlines);
        let glass_region=(native_blur || env.opaque_surface)
            .then(||resident_clip.clone().unwrap_or_else(outlines));
        self.update_position_drag(&ctx,env,dt);
        let water_view_transition = self.open && self.page == WATER_PAGE && self.subpage.is_none() && !self.sit_mode
            // 点击在本帧推进弹簧之后处理，先识别尚未同步的目标。
            && (self.water_view_t.target != self.water_view as f32 || !self.water_view_t.settled(1.0));
        let scrolling=previous_scroll.zip(self.content_scroll).is_some_and(|((old_id,old_y),(id,y))| old_id==id && old_y!=y);
        let resizing=!self.w.settled(PW) || !self.h.settled(self.expanded_height());
        if let Some(since) = self.hover_since.filter(|_| !self.open) {
            let remaining = since + intent - env.t;
            if remaining > 0.0 { ctx.request_repaint_after(std::time::Duration::from_secs_f64(remaining)); }
        }
        let shelf_scrolling=self.open && self.page==3 && self.desk.view==crate::capsule_desk::View::Original && !self.shelf.items.is_empty()
            && (self.shelf_scroll.target!=self.shelf_first as f32 || !self.shelf_scroll.settled(1.0)
                || self.shelf_x.values().any(|s|!s.settled(68.0)));
        let pet_fading=self.pet_a>0.001 && self.pet_a<0.999;
        let resident_moving=!self.resident.settled();
        let closing_tail=!self.open && (resident_moving || (!minimal_pill && pet_fading));
        let interactive_transition=face_pointer.moving.get() || closing_tail || (self.hold_slot>0.0 && self.hold_slot<1.0) || resizing || page_transition || scrolling || shelf_scrolling || water_view_transition;
        let (transitioning, ambient, interval) = self.redraw_schedule(interactive_transition, minimal_pill, pet_fading, resident_moving);
        let animating = transitioning || ambient || face_pointer.blinking.get();
        let repaint_after = interval.min(face_pointer.next_blink.get()).min(strip_repaint);
        cmds.append(&mut self.pending);
        for cmd in &cmds {
            use feedback::Action;
            match cmd {
                Cmd::Copy(_) => self.feedback(Action::Copy),
                Cmd::Media(Transport::Next) => self.feedback(Action::Next),
                Cmd::Media(Transport::Prev) => self.feedback(Action::Previous),
                Cmd::ShowShiftScene { occasion: ShiftOccasion::Lunch, .. } => self.react_face(60),
                Cmd::ShowShiftScene { occasion: ShiftOccasion::OffWork, .. } => self.react_face(61),
                _ => {}
            }
        }
        let next_hit=self.resident_hit_region(win,offset);
        if page_before!=self.page && self.open {
            let final_hit = if side {
                self.side_hit_rect(win, self.progress(), self.expanded_height()).translate(offset)
            } else { next_hit };
            self.maintain_page_scroll_band(hit, final_hit, env.cursor);
        }
        let geometry_transitioning = resizing
            || !self.notice_width.settled(1.0) || !self.resident.settled()
            || !self.drag_lift.settled(1.0) || !self.drag_stretch.settled(1.0)
            || self.position_drag.is_some() || self.pull.settling() || self.drag_glide.is_some() || self.drag_hot
            || self.leave_since.is_some() || page_transition;
        let editing = self.is_editing();
        let shelf_drop_zone = || self.settings.visible_pages[3].then(||rel(if side {self.island_rect(win,PW,self.expanded_height()).translate(offset)} else {orient(Rect::from_min_size(Pos2::new(cx-PW/2.0,top),Vec2::new(PW,96.0)))}));
        let file_drop_zone = shelf_drop_zone();
        FrameOut {
            geometry_transitioning,
            collapsed_strip: strip_settled.then(|| rel(panel.intersect(win))).filter(|r| r.is_positive()),
            region: rel(floating_toast.into_iter().chain(self.shelf_menu_rect.map(|r|r.union(r + ctx.style().visuals.popup_shadow.margin()).expand(1.0 / ctx.pixels_per_point()))).fold(region,Rect::union).intersect(ui.max_rect())),
            glass: glass_region,
            blur: native_blur,
            #[cfg(all(windows, feature = "sdk-material"))]
            material_layer,
            resident_clip,
            hit: rel(next_hit),
            page_scroll_area:self.page_scroll_area.map(rel),
            watch_outside_hover:opening_area_hovered && !inside,
            face_gaze:face_pointer.watch.get(),
            face_blinking:face_pointer.blinking.get(),
            click_through: minimal_strip && !(self.dabai.hidden && self.settings.dabai.click_only)
                && !env.cursor.is_some_and(|p|panel.contains(p)) && !self.open && self.position_drag.is_none(),
            source_hits:sources.iter().map(|s|rel(s.bounds)).collect(),
            notice_hit:notice_shape.into_iter().chain(notice_details).chain(messenger_rect).chain(self.shelf_menu_rect).reduce(|a,b|a.union(b)).map(rel),
            top_bar_notice:top_bar_notice.into_iter().chain(notice_details.map(|r|r.intersect(ui.max_rect()))).filter(|r|r.is_positive()).reduce(|a,b|a.union(b)).map(rel),
            file_drop_zone,
            expanded: self.open,
            editing,
            animating,
            page_transition,
            water_view_transition,
            // 常驻动画按环境帧交付，结束时交付一次完整的最终画面。
            interactive_transition:interactive_transition || self.position_drag.is_some() || self.pull.settling(),
            repaint_after,
            cmds,
        }
    }



    fn hit_rect(&self, cx: f32, top: f32, p: f32) -> Rect {
        let r=self.hit_rect_base(cx,top,p);
        // 胶囊离屏幕顶边有一段空隙：把光标推到屏幕最顶端也要能唤出岛。
        if self.settings.island_shape==model::IslandShape::Pill {Rect::from_min_max(Pos2::new(r.left(),r.top()-PILL_GAP),r.max)} else {r}
    }








    pub(crate) fn glassy(&self) -> bool {
        #[cfg(all(windows, feature = "sdk-material"))]
        { self.material_appearance.glass_foreground }
        #[cfg(not(all(windows, feature = "sdk-material")))]
        { false }
    }



    #[cfg(all(windows, feature = "sdk-material"))]
    fn material_glass_fill(&self, alpha: u8) -> Color32 {
        let gray = if self.glass_surface_is_light() { 248 } else { 26 };
        Color32::from_rgba_unmultiplied(gray, gray, gray, alpha)
    }

    fn glass_surface_is_light(&self) -> bool {
        if self.settings.skin.is_glass(){return self.effective_skin()==model::Skin::GlassLight;}
        #[cfg(all(windows, feature = "sdk-material"))]
        if self.glassy() && (self.material_appearance.ready || self.effective_skin() != model::Skin::Liquid) {
            return self.material_appearance.light;
        }
        self.liquid_light
    }

    fn island_overlay_fill(&self) -> Color32 {
        #[cfg(all(windows, feature = "sdk-material"))]
        if self.glassy() { return self.material_glass_fill(215); }
        self.glass_fill()
    }

    pub(crate) fn island_palette(&self)->Option<crate::skin_paint::Palette> {
        if self.new_year(){return None;}
        #[cfg(all(windows, feature = "sdk-material"))]
        if self.glassy() {
            return Some(if self.glass_surface_is_light() { crate::skin_paint::GLASS_LIGHT_READABLE } else { crate::skin_paint::GLASS_DARK });
        }
        self.skin_palette()
    }

    /// 当前岛体和设置预览使用的主题。
    pub fn effective_skin(&self)->model::Skin {
        if self.settings.skin.is_glass(){
            return if self.settings.settings_theme.dark(self.dabai.colors.dark){model::Skin::GlassDark}else{model::Skin::GlassLight}
        }
        self.settings.skin
    }

    /// 基础皮肤的换色调色板，也用于独立设置窗口的预览。
    pub(crate) fn skin_palette(&self)->Option<crate::skin_paint::Palette> {
        if self.settings.skin==model::Skin::Liquid && self.liquid_light {return Some(crate::skin_paint::GLASS_LIGHT_READABLE);}
        if self.settings.skin==model::Skin::Classic && !self.settings.settings_theme.dark(self.dabai.colors.dark) {
            let accent=self.dabai.colors.accent(false);
            return Some(crate::skin_paint::Palette{paper:[246,246,248],ink:[24,24,28],accent:Some([accent.r(),accent.g(),accent.b()]),dark_alpha:1.0,lift:1.0,darken:0.72,chip:0.85,glass_chrome:false});
        }
        match self.effective_skin() {model::Skin::Cream=>Some(crate::skin_paint::CREAM),model::Skin::GlassLight=>Some(crate::skin_paint::GLASS_LIGHT),model::Skin::GlassDark=>Some(crate::skin_paint::GLASS_DARK),model::Skin::Liquid=>Some(crate::skin_paint::GLASS_DARK),model::Skin::Classic|model::Skin::Fluid=>None}
    }

    /// 设置页预览用的岛体底色：没有真实模糊，毛玻璃按较实的玻璃表现。
    pub(crate) fn preview_fill(&self)->Color32 {
        match self.effective_skin() {
            model::Skin::GlassDark=>{let (r,g,b)=glass::GROUND_DARK;Color32::from_rgba_unmultiplied(r,g,b,215)}
            model::Skin::GlassLight=>{let [r,g,b]=glass::LIGHT_GROUND.map(|v|(v*255.0).round() as u8);Color32::from_rgba_unmultiplied(r,g,b,225)}
            _=>self.glass_fill(),
        }
    }

    /// 岛体底色：经典为纯黑；奶油为暖白；毛玻璃按当前着色量叠加深色或浅色玻璃。
    fn glass_fill(&self)->Color32 {
        let alpha=(self.glass_tint.clamp(0.0,1.0)*255.0).round() as u8;
        match self.effective_skin() {
            model::Skin::GlassDark|model::Skin::GlassLight=>{
                let (r,g,b)=glass::GROUND_DARK;
                let [r,g,b]=std::array::from_fn(|i|lerp([r,g,b][i] as f32,glass::LIGHT_GROUND[i]*255.,self.frost_light).round() as u8);
                Color32::from_rgba_unmultiplied(r,g,b,alpha)
            }
            model::Skin::Cream=>{let [r,g,b]=crate::skin_paint::CREAM.paper;Color32::from_rgb(r,g,b)}
            model::Skin::Classic if !self.settings.settings_theme.dark(self.dabai.colors.dark)=>Color32::from_rgb(246,246,248),
            model::Skin::Liquid => {
                let [r, g, b, a] = glass::recovery_plate(self.glass_surface_is_light());
                Color32::from_rgba_unmultiplied(r, g, b, a)
            }
            model::Skin::Classic=>Color32::BLACK,
            model::Skin::Fluid=>self.fluid.compose(0.5,0.5,1.0,1.0,0.0),
        }
    }

    /// 毛玻璃边缘高光：浅色玻璃更亮，像苹果的玻璃边缘。
    fn glass_rim(&self)->Color32 {
        if self.effective_skin() == model::Skin::Liquid {
            return if self.glass_surface_is_light() { Color32::from_black_alpha(70) } else { Color32::from_white_alpha(108) };
        }
        if self.effective_skin()==model::Skin::GlassDark{return Color32::from_rgba_unmultiplied(232,238,244,61);}
        let strength=if self.effective_skin()==model::Skin::GlassLight {0.55} else {glass::rim_alpha()*0.7};
        Color32::from_white_alpha((255.0*strength).round() as u8)
    }



    fn update_position_drag(&mut self,ctx:&egui::Context,env:&Env,dt:f32) {
        let limit=model::ISLAND_OFFSET_MAX as f32;
        let mut seam_strength=0.0;
        let animate = self.effective_skin()==model::Skin::Liquid && bar::animations_enabled() && ctx.style().animation_time > 0.0;
        self.pull.advance(dt);
        if let Some(mut drag)=self.position_drag.take() {
            let down = env.primary_down.unwrap_or_else(||ctx.input(|i|i.pointer.primary_down()));
            let current_id=&self.settings.display_id;
            let monitor=if *current_id==drag.original_display {drag.original_monitor.as_ref()}else{Some(current_id)};
            let disconnected=monitor.is_some_and(|id|!self.displays.iter().any(|d|d.id==*id));
            if disconnected || env.cancel_position_drag || env.screen_locked || ctx.input(|i|i.key_pressed(egui::Key::Escape)) {
                self.cancel_position_move(drag);
                return;
            }
            let mut speed=0.0;
            let mut geometry=env.cursor.zip(env.screen).map(|(p,r)|(p-r.min,r.size()));
            let mut crossed=false;
            let mut seam=None;
            let mut bottom_inset=0.0;
            let mut bottom_margins=(0.0,0.0);
            if let (Some(point),Some(active))=(env.desktop_cursor,crate::display_layout::selected(&self.displays,current_id)) {
                let zoom=self.settings.island_scale()*ctx.zoom_factor();
                // Hysteresis protects a moving pointer at the seam. The release belongs
                // to the monitor that physically contains it, including its first pixels.
                let target=if down {None} else {self.displays.iter().find(|d|{
                    (d.bounds.left..d.bounds.right).contains(&point.0) && (d.bounds.top..d.bounds.bottom).contains(&point.1)
                })}.unwrap_or_else(||crate::display_layout::drag_target(&self.displays,active,point,zoom));
                crossed=target.id!=active.id;
                let scale=target.scale(zoom);
                let b=target.dock_bounds(model::Dock::Top,self.settings.avoids_top_bar());
                let bottom=target.dock_bounds(model::Dock::Bottom,self.settings.avoids_top_bar());
                bottom_inset=(b.bottom-bottom.bottom) as f32/scale;
                bottom_margins=((bottom.left-b.left) as f32/scale,(b.right-bottom.right) as f32/scale);
                geometry=Some((Vec2::new((point.0-b.left) as f32,(point.1-b.top) as f32)/scale,
                    Vec2::new((b.right-b.left) as f32,(b.bottom-b.top) as f32)/scale));
                seam=self.displays.iter().filter(|d|d.id!=target.id)
                    .filter_map(|d|crate::display_layout::shared_edge(target.bounds,d.bounds,point))
                    .map(|(depth,dock)|(depth as f32/scale,dock))
                    .min_by(|a,b|a.0.abs().total_cmp(&b.0.abs()));
                if crossed {
                    self.settings.display_id=if Some(&target.id)==drag.original_monitor.as_ref() {drag.original_display.clone()}else{target.id.clone()};
                    self.crossed_at=if animate {self.t}else{f64::NEG_INFINITY};
                    self.center_locked=false;
                }
            }
            if let Some((cursor,size))=geometry {
                let edges=[(model::Dock::Top,cursor.y.max(0.0)),(model::Dock::Left,cursor.x.max(0.0)),(model::Dock::Right,(size.x-cursor.x).max(0.0)),(model::Dock::Bottom,(size.y-bottom_inset-cursor.y).max(0.0))];
                let nearest=crate::liquid_drag::nearest(cursor,size,bottom_inset,self.dock());
                let distance=edges.iter().find(|(dock,_)|*dock==nearest).unwrap().1;
                let current=edges.iter().find(|(dock,_)|*dock==self.dock()).unwrap().1;
                // 靠近新边缘才换边；角落保留缓冲，防止横竖形态来回跳变。
                let mut target=Some(nearest).filter(|dock|*dock!=self.dock() && distance<=64.0 && distance+24.0<current);
                // 左右对侧：过了中线、明显更靠近另一侧就换过去，不必甩到屏幕尽头；中线附近留缓冲不来回跳。
                if target.is_none() && self.side() {
                    let (opposite,far)=if self.dock()==model::Dock::Left {(model::Dock::Right,edges[2].1)}else{(model::Dock::Left,edges[1].1)};
                    if far+size.x*0.07<current {target=Some(opposite);}
                }
                if crossed {target=Some(seam.filter(|(depth,_)|depth.abs()<=64.0).map_or(nearest,|(_,dock)|dock));}
                if !down && self.dock()!=nearest {target=Some(nearest);}
                let switch=target.is_some();
                if let Some(dock)=target {self.settings.dock=dock;}
                if let Some((depth,_))=seam.filter(|(_,dock)|*dock==self.dock()) {
                    seam_strength=(1.0-smoothstep(16.0,72.0,depth))*smoothstep(-16.0,0.0,depth);
                }
                let (left_margin,right_margin)=if self.dock()==model::Dock::Bottom {bottom_margins}else{(0.0,0.0)};
                let (position,length,extent,start)=if self.side() {(cursor.y,size.y,crate::side_dock::SIDE_HALF_EXTENT,drag.start.y)}
                    else {(cursor.x-left_margin,size.x-left_margin-right_margin,crate::display_layout::horizontal_half_extent(self.horizontal_width),drag.start.x-left_margin)};
                let travel=(length/2.0-extent).max(0.0);
                let desired=if switch {position-length/2.0}
                    else {drag.offset/limit*travel+position-start};
                let raw=if travel>0.0 {(desired/travel*limit).clamp(-limit,limit)}else{0.0};
                let along_overflow=desired-desired.clamp(-travel,travel);
                let compact_half=if self.side() {crate::side_dock::SIDE_BAR_W*0.5}else{PH*0.5};
                let resting_depth=compact_half+if self.settings.island_shape==model::IslandShape::Pill {PILL_GAP}else{0.0};
                let cursor_depth=edges.iter().find(|(dock,_)|*dock==self.dock()).unwrap().1;
                let grab=if self.dock()!=drag.original.0 || self.settings.display_id!=drag.original_display {resting_depth} else {
                    let pull=(cursor_depth-drag.normal_grab).max(0.0);
                    lerp(drag.normal_grab,drag.normal_grab.min(resting_depth*1.6),smoothstep(4.0,42.0,pull))
                };
                let normal=(cursor_depth-grab).max(0.0);
                let shear=drag.original_along-cursor.dot(crate::liquid_drag::tangent(self.dock()));
                // A notch pulled along the edge peels up briefly before the bridge breaks.
                let peel=if animate && down && self.settings.island_shape!=model::IslandShape::Pill && !self.pull.separated() {
                    4.5*smoothstep(2.0,20.0,shear.abs())*(1.0-smoothstep(44.0,96.0,shear.abs()))
                }else{0.0};
                self.pull.follow(normal.max(peel),if normal>0.5 {along_overflow}else{0.0},shear,switch || crossed);
                // 居中和拖动前的位置有轻微吸附，窗口弹簧会把这一下「吸过去」。
                // 居中带滞回：进入范围小、松开范围大；刚吸住时岛体轻轻一沉，像卡进了槽位。
                let free=self.pull.separated() && normal>1.0 && down;
                let centered=!free && raw.abs()<=if self.center_locked {CENTER_RELEASE}else{DRAG_MAGNET};
                if centered && !self.center_locked {
                    self.center_lock_at=self.t;
                    self.drag_lift.vel-=2.8;
                }
                self.center_locked=centered;
                let original=Some(drag.original.1 as f32).filter(|_|!free && self.dock()==drag.original.0 && self.settings.display_id==drag.original_display);
                let target=if centered {0.0}else{original.filter(|p|(raw-p).abs()<=DRAG_MAGNET).unwrap_or(raw)};
                self.settings.island_offset=target.round() as i32;
                let glide=self.drag_glide.get_or_insert_with(||anim::Spring::new(drag.offset,GLIDE_FOLLOW.0,GLIDE_FOLLOW.1));
                glide.target=target;
                if !animate || self.pull.separated() && normal>1.0 {glide.snap(target);}
                if switch {
                    // 换边时画布横竖互换，位置和外形直接到位，避免从旧边缘滑过去。
                    glide.snap(target);
                    drag.start=cursor;drag.offset=if travel>0.0 {desired/travel*limit}else{0.0};
                    let (bw,bh)=self.base_size();
                    self.w.snap(bw);self.h.snap(bh);
                    self.drag_stretch.snap(0.0);
                }
                if travel>0.0 {speed=self.drag_glide.map_or(0.0,|g|g.vel.abs()/limit*travel);}
            }
            self.drag_stretch.target=(speed/STRETCH_SPEED).min(1.0)*STRETCH_MAX;
            if !down {
                self.position_drag=None;
                self.pull.release(animate);
                self.hover_lock=true;
                self.drag_stretch.target=0.0;
                if let Some(glide)=&mut self.drag_glide {
                    glide.tune(GLIDE_SETTLE.0,GLIDE_SETTLE.1);
                    glide.target=self.settings.island_offset as f32;
                }
                if self.settings.display_id!=drag.original_display || (self.dock(),self.settings.island_offset)!=drag.original {self.settings.save();}
            }else{
                self.position_drag=Some(drag);
            }
        }
        self.settle_drag(animate, seam_strength, dt);

    }


    pub fn dragging_position(&self)->bool {self.position_drag.is_some()}

    pub fn tracking_position_pointer(&self)->bool { self.dragging_position() || self.resident_press.is_some() || self.resident_sort.is_some() }

    fn floating_lens(&self)->bool { self.effective_skin()==model::Skin::Liquid && self.pull.rounded() }

    /// Translation of the real window in DIPs. The part containing the strand remains
    /// inside the ordinary canvas so the attached end can reach the screen edge.
    pub fn drag_window_offset(&self)->Vec2 {self.pull.host_offset(self.dock())}



    fn start_position_drag(&mut self,start:Pos2,screen:Rect) {
        if self.position_drag.is_some() {return;}
        self.resident_press=None;
        self.resident_pet_press=None;
        self.pull=Default::default();
        let offset=self.settings.island_offset;
        let original_monitor=crate::display_layout::selected(&self.displays,&self.settings.display_id).map(|d|d.id.clone());
        let point=start-screen.min;
        self.dabai.hidden=false;
        self.dabai.last_touch=Some(self.t);
        self.strip_wake=None;
        self.position_drag=Some(PositionDrag{original_display:self.settings.display_id.clone(),original_monitor,start:point,offset:offset as f32,
            original:(self.dock(),offset),normal_grab:crate::liquid_drag::depth(point,screen.size(),self.dock()),
            original_along:point.dot(crate::liquid_drag::tangent(self.dock()))});
        let mut glide=anim::Spring::new(offset as f32,GLIDE_FOLLOW.0,GLIDE_FOLLOW.1);
        if let Some(g)=self.drag_glide {glide.pos=g.pos;glide.vel=g.vel;}
        self.drag_glide=Some(glide);
        // 本来就在中间：直接显示已居中，不重复扫光。
        self.center_locked=offset==0;
        // 拿起时给一点初速度，按下后立刻有反馈。
        self.drag_lift.vel=self.drag_lift.vel.max(4.0);
    }



    // ---------------------------------------------------------------
    // 顶栏：电池 + 日期 + 时钟。药丸里的电池与时钟会「飞」到顶栏位置（共享元素过渡）。
    // ---------------------------------------------------------------



    /// 展开时淡出常驻时间和电池，留给卡片操作。
    /// 左右停靠时竖排内容随展开淡出，顶栏随面板内容淡入。
    fn resident_header(&mut self, base: &Card, panel: Rect, cx: f32, p: f32, reveal: f32, env: &Env, resident_day: Option<&ResidentDay>) {
        let original=self.desk.view==crate::capsule_desk::View::Original&&!self.desk.overflow;
        let transition=smoothstep(0.03,0.85,p);
        if !original && transition>=0.999{return;}
        let header=if original{base.shifted(0.0,crate::desk_ui::HEADER*transition)}else{base.faded(1.0-transition)};
        let padded=header.shifted(0.,(self.capsule_height()-BAR_H)*0.5*(1.-transition));
        let base=&padded;
        if !self.side() {self.shared_header(base,cx,p,reveal,env,resident_day);return;}
        let bar_alpha=1.0-smoothstep(0.0,0.3,p);
        let minimal=self.effective_minimal()&&self.notification_bell().is_none();
        if bar_alpha>0.004 && !minimal {
            let c=base.shifted(panel.min.x-base.origin.x,panel.min.y-base.origin.y).faded(bar_alpha);
            let c=if bar_alpha<0.8 {c.ghost()} else {c};
            self.side_bar(&c,panel.width(),panel.height(),env,resident_day);
        }
        if reveal>0.004 {self.shared_header(&base.faded(reveal),base.origin.x+PW/2.0,1.0,reveal,env,None);}
    }

    fn update_pet(&mut self, env: &Env, cx: f32, top: f32, elapsed: f32) {
        let cx=cx+self.resident.position(bar::PET);
        let idle = self.idle_for();
        if self.pet.last_idle >= self.opts.pet_idle && idle < 1.0
            && matches!(self.pet.state, PetState::Dozing | PetState::Sleeping) {
            self.pet.waking_until = self.t + 2.2;
        }
        self.pet.last_idle = idle;
        self.pet.hovered = env.cursor.is_some_and(|p| (p.x-cx).abs() <= BAR_W/2.0+24.0 && (top..top+70.0).contains(&p.y));
        self.pet.worried = self.settings.show_battery && env.battery.is_some_and(|v|v<=20) && !env.charging || env.network == Some(false);
        let home_visible = self.open && self.desk.view == crate::capsule_desk::View::Home;
        let resident_enabled = self.settings.pet && !self.effective_minimal();
        if !resident_enabled && !home_visible { self.pet.reaction = None; self.pet.waking_until = 0.0; self.pet.expressions.clear(); }
        let available = self.pet_enabled() && !self.open && !self.drag_hot
            && (!self.folding_residents() || self.resident.target.x[bar::PET].is_some());
        let shown = available;
        self.pet_a = anim::approach(self.pet_a, if shown {1.0}else{0.0}, 9.0, self.dt);
        let visible = available && self.pet_a > 0.7 && self.progress() < 0.1;
        let side_visible = resident_enabled && self.side() && !self.open && !self.drag_hot;
        self.pet.advance(elapsed.min(1.0), visible || side_visible || home_visible);
        let state = self.pet_state();
        let lyric_face = state == crate::pet::PetState::Music && !self.drag_hot && self.lyric_owns_portrait();
        self.pet.step(state, self.dt, visible || side_visible || home_visible || lyric_face);
    }

    // ---------------------------------------------------------------
    // 面板主体：页标题 + 页面（带切页过渡）+ 翻页箭头 + 页码豆
    // ---------------------------------------------------------------






    fn page_title(&self, page: usize, c: &Card) {
        let label = match page {
            MUSIC_PAGE => crate::tr!("音乐播放","Now playing"),
            WATER_PAGE => crate::tr!("健康提醒","Health"),
            TODO_PAGE => crate::tr!("待办清单","Tasks"),
            MAIL_PAGE => crate::tr!("邮箱","Mail"),
            QUOTA_PAGE => crate::tr!("AI 额度","AI usage"),
            CALENDAR_PAGE => crate::tr!("日历与日程","Calendar"),
            WEATHER_PAGE => crate::tr!("天气","Weather"),
            PERFORMANCE_PAGE => crate::tr!("系统性能","Performance"),
            BLUETOOTH_PAGE => crate::tr!("无线设备","Devices"),
            PAYROLL_PAGE => crate::tr!("实时工资","Live pay"),
            _ => return,
        };
        c.card_heading(label);
    }

    fn render_page(&mut self, page: usize, c: &Card, header: &Card, env: &Env, cmds: &mut Vec<Cmd>) {
        // 页面内容横向滑动，右侧操作只随切页淡入淡出，避免滑过图钉。
        let actions=header;
        match page {
            0 => self.page_music(c, env, cmds),
            1 => self.page_focus(c, header, env),
            2 => self.page_water(c, header, env),
            3 => self.page_shelf(c, header, env, cmds),
            4 => {self.page_todo(c,header, env, cmds);
            }
            5 => self.page_mail(c, env, cmds),
            6 => self.page_quota(c,actions),
            PERFORMANCE_PAGE => self.page_performance(c),
            8 => self.page_weather(c,actions,env,cmds),
            BLUETOOTH_PAGE => self.page_wireless(c,env),
            CALENDAR_PAGE => self.page_calendar(c,header,env),
            PAYROLL_PAGE => self.payroll_page(c),
            _ => self.page_settings(c),
        }
    }


    // ---------------------------------------------------------------
    // 每帧推进：番茄钟、饮水提醒、跨天
    // ---------------------------------------------------------------

    fn poll_due_tasks(&mut self, env: &Env) {
        if !self.module_on(TODO_PAGE) || self.todos.items.is_empty() { return; }
        let minute = format!("{} {}", env.today, env.clock.get(..5).unwrap_or("00:00"));
        let mut notices = Vec::new();
        for task in &mut self.todos.items {
            if task.reminder_due(&minute) {
                task.mark_reminded(&minute);
                notices.push(task.text.clone());
            }
        }
        if !notices.is_empty() {
            self.todos.save();
            for label in notices { self.alert("待办到时间了", label, 4, true); }
        }
    }

    fn poll_due_meetings(&mut self, now: i64) {
        let lead = i64::from(self.settings.mail_ics) * 60;
        let scheduled = |event: &mail::Meeting| !event.all_day
            && (event.start.saturating_sub(lead)..event.start.saturating_add(60)).contains(&now);
        let mut due = Vec::new();
        let mut consider = |event: &mail::Meeting, source: &'static str, from_mail: bool| {
            let key = calendar::dedupe_key(event);
            if self.mail.fired.contains(&key) { return; }
            if from_mail && self.settings.ignored_mail_events.contains(&key) { return; }
            due.push((key, event.clone(), source));
        };
        for local in &self.calendar.local {
            if let Some(start) = local.reminder_at() {
                let end = if local.event.all_day { start } else { local.event.start };
                if (start..end.saturating_add(60)).contains(&now) {
                    consider(&local.event, "本机日程", false);
                }
            }
        }
        for (event, provider) in self.work_event_iter(None) {
            if scheduled(event) {
                consider(event, provider.map(calendar::Provider::chinese_label).unwrap_or("日历"), false);
            }
        }
        if self.mail_active() {
            for event in self.mail.recent.iter().filter_map(|mail| mail.meeting.as_ref()) {
                if scheduled(event) { consider(event, "邮件邀请", true); }
            }
        }
        // A local appointment takes precedence when another source reports the same occurrence.
        for (key, event, source) in due {
            if self.mail.fired.insert(key) { self.meeting_alert(event, source.into(), CALENDAR_PAGE); }
        }
    }



    /// Queue only the selected track. A late response for the earlier song loses its receiver.
    fn start_lyrics(&mut self,key:String,keep:Option<lyrics::Lyrics>,retry:bool) {
        let media=&self.media;
        let attempts=if retry {self.ly.attempts.saturating_add(1)}else{0};
        // The caption may carry both fields. Only split for the search, keeping
        // the original title and player identity for display and stale-result checks.
        let (title, artist) = lyric_query_fields(media);
        let job=LyricsJob {source:media.source.clone(),title,artist,
            duration:media.duration,song_id:media.song_id,manual:self.ly.manual_retry};
        // A credit refinement can retain the text but not the prior edition's runtime.
        let mut keep = keep;
        if let Some(text) = &mut keep { text.recording_seconds = None; }
        self.ly=LyricsState {key,loading:keep.is_none(),lyrics:keep,song:Some(LyricSong::of(media)),
            song_id:media.song_id,attempts,pending:Some(job),..Default::default()};
    }




}
