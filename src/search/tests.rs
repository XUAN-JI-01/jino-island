//! Feed the actual panel keyboard and pointer events, using a disposable catalog.
use super::*;
use egui::{pos2, Event, Modifiers, Pos2, Rect, Vec2};

fn demo() -> Vec<Shortcut> {
    let windows =
        PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()));
    let sys = windows.join("System32");
    [
        (
            "Microsoft Edge",
            PathBuf::from(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"),
        ),
        ("资源管理器", windows.join("explorer.exe")),
        ("控制面板", sys.join("control.exe")),
        ("计算器", sys.join("calc.exe")),
        ("记事本", sys.join("notepad.exe")),
        (
            "Google Chrome",
            PathBuf::from(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
        ),
        (
            "Windows PowerShell",
            sys.join(r"WindowsPowerShell\v1.0\powershell.exe"),
        ),
        ("远程桌面连接", sys.join("mstsc.exe")),
        ("任务管理器", sys.join("Taskmgr.exe")),
        ("字符映射表", sys.join("charmap.exe")),
        ("终端", sys.join("cmd.exe")),
        ("放大镜", sys.join("Magnify.exe")),
        ("屏幕键盘", sys.join("osk.exe")),
        ("注册表编辑器", windows.join("regedit.exe")),
        ("资源监视器", sys.join("resmon.exe")),
        ("磁盘清理", sys.join("cleanmgr.exe")),
        ("事件查看器", sys.join("eventvwr.exe")),
        ("系统信息", sys.join("msinfo32.exe")),
        ("音量合成器", sys.join("SndVol.exe")),
        (
            "Windows Media Player",
            PathBuf::from(r"C:\Program Files\Windows Media Player\wmplayer.exe"),
        ),
        ("凭据管理器", sys.join("VaultCmd.exe")),
        ("Windows 安全中心", sys.join("SecurityHealthSystray.exe")),
    ]
    .into_iter()
    .map(|(s, target)| Shortcut {
        label: s.into(),
        target,
    })
    .collect()
}
fn context() -> egui::Context {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    egui_extras::install_image_loaders(&ctx);
    ctx
}
fn frame(
    ctx: &egui::Context,
    state: &mut Search,
    pins: &[Shortcut],
    size: Vec2,
    dpi: f32,
    dark: bool,
    events: Vec<Event>,
) -> (egui::FullOutput, Option<Item>) {
    let mut raw = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
        focused: true,
        events,
        ..Default::default()
    };
    raw.viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = Some(dpi);
    let mut chosen = None;
    let out = ctx.run(raw, |ctx| {
        chosen = state.draw_panel(ctx, pins, false, dark);
    });
    (out, chosen)
}
fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        modifiers,
        physical_key: None,
        pressed: true,
        repeat: false,
    }
}
fn click(p: Pos2) -> Vec<Event> {
    let mut events = vec![Event::PointerMoved(p)];
    events.extend([true, false].map(|pressed| Event::PointerButton {
        pos: p,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }));
    events
}
fn bounds(out: &egui::FullOutput, name: &str) -> Rect {
    out.shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == name => {
                Some(t.galley.mesh_bounds.translate(t.pos.to_vec2()))
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("Missing label {name}"))
}
#[test]
fn commands_pins_and_file_filter() {
    let pins = demo();
    let mut s = Search::default();
    s.start_panel();
    s.query = "天气".into();
    s.files = vec!["天气资料.xlsx".into()];
    let entries = s.entries(&pins);
    assert!(entries.contains(&Item::Settings(12)));
    assert!(entries.contains(&Item::File("天气资料.xlsx".into())));
    s.page = Page::Files;
    assert_eq!(s.entries(&pins), vec![Item::File("天气资料.xlsx".into())]);
    s.request();
    s.query = "剪贴板".into();
    assert!(s.entries(&pins).contains(&Item::Clipboard));
    s.menu.toggle(pins[0].clone(), &pins, &[]);
    assert!(!s.menu.is_pinned(&pins[0], &pins, &[]));
    s.menu.toggle(pins[0].clone(), &pins, &[]);
    assert!(s.menu.is_pinned(&pins[0], &pins, &[]));
}
#[test]
fn keyboard_and_pointer_routes() {
    let ctx = context();
    let pins = demo();
    let mut s = Search::default();
    s.request();
    let run = |s: &mut Search, events| frame(&ctx, s, &pins, vec2(800., 600.), 1., true, events);
    run(&mut s, vec![]);
    run(&mut s, vec![key(Key::Enter, Modifiers::NONE)]);
    assert_eq!(s.page, Page::Guide);
    assert!(s.back());
    run(&mut s, vec![]);
    run(&mut s, vec![key(Key::ArrowDown, Modifiers::NONE)]);
    assert_eq!(s.selection, 1);
    run(&mut s, vec![key(Key::K, Modifiers::CTRL)]);
    assert!(matches!(
        s.actions.first(),
        Some(Action::Open(Item::Clipboard))
    ));
    assert!(s.back());
    run(&mut s, vec![]);
    assert_eq!(
        run(&mut s, click(pos2(105., 245.))).1,
        Some(Item::Clipboard)
    );
    run(&mut s, click(pos2(765., 576.)));
    assert!(s.keep_open);
    run(&mut s, click(pos2(36., 576.)));
    assert_eq!(s.page, Page::Recent);
    assert!(s.back());
    run(&mut s, vec![]);
    run(&mut s, click(pos2(103., 358.)));
    assert_eq!(s.page, Page::Files);
    s.start_panel();
    let start = |s: &mut Search, events| frame(&ctx, s, &pins, vec2(820., 866.), 1., true, events);
    start(&mut s, vec![]);
    assert_eq!(
        start(&mut s, click(pos2(76., 160.))).1,
        Some(Item::App(pins[0].clone()))
    );
    start(&mut s, click(pos2(751., 426.)));
    assert_eq!(s.page, Page::More);
    assert!(s.back());
    start(&mut s, vec![]);
    start(&mut s, click(pos2(744., 607.)));
    let (out, _) = start(&mut s, vec![]);
    bounds(&out, "视图: 名称");
    start(&mut s, click(pos2(728., 102.)));
    let (out, _) = start(&mut s, vec![]);
    bounds(&out, "显示更多信息");
}
#[cfg(all(windows, feature = "sdk-material"))]
#[test]
fn actual_panels_at_desktop_scales() {
    let pins = demo();
    for start in [false, true] {
        for dark in [true, false] {
            for narrow in [false, true] {
                let mut state = Search::default();
                if start {
                    state.start_panel();
                    state.menu.added = pins.iter().skip(8).take(6).cloned().collect();
                } else {
                    state.request();
                }
                let ctx = context();
                let size = if narrow {
                    vec2(374., 402.)
                } else if start {
                    vec2(820., 866.)
                } else {
                    vec2(800., 600.)
                };
                let dir = std::env::var_os("CAPSULE_DESK_SHOTS").map(PathBuf::from);
                let mut raster =
                    crate::preview_raster::Raster::new(size.x as usize, size.y as usize);
                for dpi in [1., 1.25, 1.5, 2.] {
                    let save = dpi == 1. && dir.is_some();
                    let passes = if save && start && !narrow {
                        85
                    } else if save {
                        24
                    } else {
                        2
                    };
                    for n in 0..passes {
                        let (out, chosen) = frame(&ctx, &mut state, &pins, size, dpi, dark, vec![]);
                        assert!(chosen.is_none());
                        if save {
                            raster.update_textures(&out.textures_delta);
                        }
                        if n + 1 == passes {
                            let centered = |s: &str, y: f32| {
                                let b = bounds(&out, s);
                                assert!(
                                    (b.center().y - y).abs() * dpi <= 1.02,
                                    "{s} at {dpi} expected y {y}, got {b:?}"
                                );
                                assert!(b.left() >= 0. && b.right() <= size.x);
                            };
                            if start {
                                centered("已固定", 102.);
                                centered("显示简略信息", 102.);
                                centered("本地账户", size.y - 32.);
                                if !narrow {
                                    centered("推荐的项目", 426.);
                                    centered("全部显示", 426.);
                                    centered("全部", 607.);
                                    centered("视图: 类别", 607.);
                                }
                            } else {
                                centered("搜索启动应用/文件/指令", 34.);
                                centered("全局搜使用指南", 144.);
                                centered("快速上手", 144.);
                                centered("剪贴板历史", 246.);
                                centered("剪贴板管理", 246.);
                                centered("打开", size.y - 24.);
                                centered("操作", size.y - 24.);
                            }
                            if save {
                                raster.buf.fill([0.05, 0.05, 0.06, 1.]);
                                raster.draw(
                                    &ctx.tessellate(out.shapes, out.pixels_per_point),
                                    out.pixels_per_point,
                                );
                                let mut rgba = Vec::new();
                                raster.to_rgba8(&mut rgba);
                                let file = format!(
                                    "{}-{}{}.png",
                                    if start { "start" } else { "search" },
                                    if dark { "dark" } else { "light" },
                                    if narrow { "-narrow" } else { "" }
                                );
                                image::save_buffer(
                                    dir.as_ref().unwrap().join(file),
                                    &rgba,
                                    raster.w as u32,
                                    raster.h as u32,
                                    image::ColorType::Rgba8,
                                )
                                .unwrap();
                            }
                        }
                        if save {
                            raster.free_textures(&out.textures_delta);
                            std::thread::sleep(Duration::from_millis(22));
                        }
                    }
                }
            }
        }
    }
}
