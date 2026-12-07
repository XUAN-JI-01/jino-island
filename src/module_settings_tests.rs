use super::*;

fn first_tool_switch(h: &H) -> Rect {
    h.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Rect(fill) if fill.rect.size() == egui::vec2(crate::extras::SETTINGS_SWITCH_W, 20.0)
            && fill.rect.left() > 180.0 && shape.clip_rect.contains_rect(fill.rect) => Some(fill.rect),
        _ => None,
    }).min_by(|a,b|a.center().y.total_cmp(&b.center().y)).expect("工具标题应有独立总开关")
}

#[test]
fn disabled_module_settings_dismiss_existing_popups_and_allow_reenabling() {
    use crate::app::{CALENDAR_PAGE, MAIL_PAGE, PAGE_SETTINGS_TABS, QUOTA_PAGE, WEATHER_PAGE};
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    for page in [MAIL_PAGE,CALENDAR_PAGE,QUOTA_PAGE,WEATHER_PAGE] {
        let mut h=H::new();
        h.app.set_page_visible(page,false);
        h.app.settings_tab=PAGE_SETTINGS_TABS[page];
        h.app.open_settings();
        h.ctx.set_embed_viewports(false);
        match page {
            MAIL_PAGE=>h.app.mail.form.open=true,
            CALENDAR_PAGE=>h.app.calendar.form.open=true,
            QUOTA_PAGE=>h.app.quota.connect_open=true,
            WEATHER_PAGE=>h.app.weather_source.tutorial_open=true,
            _=>unreachable!(),
        }

        for _ in 0..3 {draw_page_management(&mut h,vec![]);}
        assert!(!h.app.mail.form.open && !h.app.calendar.form.open
            && !h.app.quota.connect_open && !h.app.weather_source.tutorial_open,
            "关闭的模块应收起旧设置弹窗：{page}");
        let enable=first_tool_switch(&h).center();
        click_page_management(&mut h,enable);
        assert!(h.app.module_on(page),"独立设置页应可重新启用模块：{page}");
        assert!(crate::model::Settings::load().visible_pages[page]);
    }
}

#[test]
fn music_header_switch_preserves_lyrics_and_only_title_opens_card() {
    use crate::app::{MUSIC_PAGE,PAGE_SETTINGS_TABS};
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    h.app.settings.island_lyrics=true;
    h.app.settings.lyrics_enabled=false;
    h.app.settings_tab=PAGE_SETTINGS_TABS[MUSIC_PAGE];
    h.app.open_settings();
    h.ctx.set_embed_viewports(false);
    for _ in 0..3 {draw_page_management(&mut h,vec![]);}
    let track=first_tool_switch(&h);
    let title=page_management_text_rects(&h,"音乐").find(|rect|rect.left()>180.0
        && (rect.center().y-track.center().y).abs()<24.0).expect("音乐标题链接").center();
    click_page_management(&mut h,track.center());
    draw_page_management(&mut h,vec![]);
    assert!(h.app.settings_open && !h.app.module_on(MUSIC_PAGE));
    click_page_management(&mut h,title);
    assert!(h.app.settings_open && !h.app.module_on(MUSIC_PAGE));
    click_page_management(&mut h,track.center());
    draw_page_management(&mut h,vec![]);
    assert!(h.app.settings_open && h.app.module_on(MUSIC_PAGE));
    assert!(h.app.settings.island_lyrics && !h.app.settings.lyrics_enabled);
    click_page_management(&mut h,title);
    assert!(!h.app.settings_open && h.app.open);
    assert_eq!(h.app.page(),MUSIC_PAGE);
}

#[test]
fn settings_switch_accepts_tab_and_space_and_respects_disabled_state(){
    let ctx=egui::Context::default();
    let mut on=false;
    let key=|key,pressed|egui::Event::Key{key,physical_key:None,pressed,repeat:false,modifiers:Default::default()};
    let frame=|enabled,events,on:&mut bool|{
        let _=ctx.run(egui::RawInput{events,..Default::default()},|ctx|{
            egui::CentralPanel::default().show(ctx,|ui|{
                ui.add_enabled_ui(enabled,|ui|crate::extras::setting_row(ui,"Music","Playback controls",on));
            });
        });
    };
    frame(true,vec![],&mut on);
    frame(true,vec![key(egui::Key::Tab,true)],&mut on);
    frame(true,vec![key(egui::Key::Tab,false)],&mut on);
    assert!(ctx.memory(|m|m.focused().is_some()));
    frame(true,vec![key(egui::Key::Space,true)],&mut on);
    assert!(on,"空格应启用当前聚焦的开关");
    frame(false,vec![key(egui::Key::Space,false)],&mut on);
    frame(false,vec![key(egui::Key::Space,true)],&mut on);
    assert!(on,"禁用的开关应保留偏好");
}
