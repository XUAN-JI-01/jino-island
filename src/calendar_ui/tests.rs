use super::*;
#[test]
fn featured_calendar_excludes_ended_and_all_day_events() {
    let make=|uid:&str,start,end,all_day|mail::Meeting{uid:uid.into(),title:uid.into(),start,end:Some(end),all_day,at:String::new()};
    let events=[make("全天",0,86400,true),make("已结束",10,20,false),make("下一场",200,300,false),make("进行中",80,150,false)];
    let entries:Vec<_>=events.iter().map(|event|Entry{event,sources:vec![Source::Local]}).collect();
    assert_eq!(featured_index(&entries,None,100),Some(3));
    assert_eq!(featured_index(&entries,None,160),Some(2));
    assert_eq!(featured_index(&entries,Some(entry_key(&events[0]).as_str()),160),Some(2));
    assert_eq!(featured_index(&entries,None,400),None);
    assert!(has_ended(&events[1],20));
}
#[test]
fn source_svg_rasterizes_at_notification_size_and_screen_scale() {
    for source in [Source::Mail("test"),Source::Calendar(Some(calendar::Provider::Feishu)),Source::Calendar(Some(calendar::Provider::WeCom))] {
    let ctx=egui::Context::default();egui_extras::install_image_loaders(&ctx);
    let raw=egui::RawInput{viewports:std::iter::once((egui::ViewportId::ROOT,egui::ViewportInfo{native_pixels_per_point:Some(2.0),..Default::default()})).collect(),..Default::default()};
    let output=ctx.run(raw,|ctx|{
        egui::CentralPanel::default().show(ctx,|ui|{
            let c=Card::new(ui,egui::Pos2::ZERO,ui.clip_rect());
            source_icon(&c,source,0.0,0.0,13.0);
            source_icon(&c,source,40.0,0.0,28.0);
        });
    });
    assert!(output.textures_delta.set.iter().any(|(_,delta)|delta.image.size()==[56,56]),"放大的通知图标必须按屏幕像素重新栅格化，不能拉伸小图：{:?}",output.textures_delta.set.iter().map(|(_,d)|d.image.size()).collect::<Vec<_>>());
    }
}

#[test]
fn dingtalk_logo_rasterizes_at_screen_size_and_reuses_textures(){
    let ctx=egui::Context::default();egui_extras::install_image_loaders(&ctx);
    let frame=|ctx:&egui::Context|ctx.run(egui::RawInput{
        viewports:std::iter::once((egui::ViewportId::ROOT,egui::ViewportInfo{native_pixels_per_point:Some(2.0),..Default::default()})).collect(),..Default::default()
    },|ctx|{egui::CentralPanel::default().show(ctx,|ui|{
        let c=Card::new(ui,egui::Pos2::ZERO,ui.clip_rect());
        source_icon(&c,Source::Calendar(Some(calendar::Provider::DingTalk)),0.0,0.0,20.0);
        source_icon(&c.scaled(50.0,0.0,1.5),Source::Calendar(Some(calendar::Provider::DingTalk)),50.0,0.0,20.0);
    });});
    let first=frame(&ctx);let sizes=first.textures_delta.set.iter().map(|(_,delta)|delta.image.size()).collect::<Vec<_>>();
    assert!(sizes.contains(&[32,32]) && sizes.contains(&[48,48]),"图标应按实际物理像素过滤，而非直接缩小原始大图：{sizes:?}");
    let logo=first.textures_delta.set.iter().find_map(|(_,delta)|match &delta.image{egui::ImageData::Color(image) if image.size==[32,32]=>Some(image),_=>None}).unwrap();
    let rows=(0..32).filter(|y|logo.pixels[y*32..(y+1)*32].iter().any(|pixel|pixel.a()>=128)).collect::<Vec<_>>();
    assert!(rows.last().unwrap()-rows.first().unwrap()+1>=30,"钉钉标记不能因重复留白而缩小到丢失翅膀和闪电细节");
    let next=frame(&ctx);
    assert!(!next.textures_delta.set.iter().any(|(_,delta)|matches!(delta.image.size(),[32,32]|[48,48])),"不同显示尺寸应各自复用贴图，不能每帧重新上传");
}
#[test]
fn date_markers_merge_repeat_sources_and_show_at_most_three_colors() {
    let feishu=Source::Calendar(Some(calendar::Provider::Feishu));
    let mail=Source::Mail("work@example.com");
    assert_eq!(marker_colors(&[feishu,mail,Source::Mail("other@example.com"),feishu]),vec![feishu.color(),mail.color()]);
    let colors=marker_colors(&[feishu,Source::Calendar(Some(calendar::Provider::DingTalk)),Source::Calendar(Some(calendar::Provider::WeCom)),mail]);
    assert_eq!(colors.len(),3);
    assert!(colors.iter().enumerate().all(|(i,color)|!colors[..i].contains(color)));
}
