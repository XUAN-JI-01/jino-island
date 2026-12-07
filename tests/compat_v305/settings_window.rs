#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn fluent_settings_caption_uses_dwm_and_yields_to_contrast_theme(){
        use windows::{core::w,Win32::{Foundation::HWND,Graphics::Dwm::{
            DwmGetWindowAttribute,DWM_SYSTEMBACKDROP_TYPE,DWMSBT_MAINWINDOW,DWMSBT_NONE,DWMWA_SYSTEMBACKDROP_TYPE,
        },UI::WindowsAndMessaging::{CreateWindowExW,DestroyWindow,WS_EX_TOOLWINDOW,WS_OVERLAPPEDWINDOW}}};
        struct HiddenWindow(HWND);
        impl Drop for HiddenWindow {fn drop(&mut self){unsafe{let _=DestroyWindow(self.0);}}}
        let window=HiddenWindow(unsafe{CreateWindowExW(WS_EX_TOOLWINDOW,w!("STATIC"),w!("Jino的小岛设置"),
            WS_OVERLAPPEDWINDOW,0,0,260,160,None,None,None,None)}.unwrap());
        let current=||{
            let mut kind=DWM_SYSTEMBACKDROP_TYPE::default();
            unsafe{DwmGetWindowAttribute(window.0,DWMWA_SYSTEMBACKDROP_TYPE,std::ptr::from_mut(&mut kind).cast(),
                std::mem::size_of_val(&kind) as u32)}.map(|_|kind)
        };
        if current().is_err(){return;} // Older Windows builds do not expose this attribute.
        let ctx=egui::Context::default();
        let id=egui::ViewportId::from_hash_of("daozai-settings");
        for (contrast,expected) in [(false,DWMSBT_MAINWINDOW),(true,DWMSBT_NONE)] {
            let raw=egui::RawInput{viewport_id:id,viewports:std::iter::once((id,egui::ViewportInfo::default())).collect(),..Default::default()};
            let _=ctx.run(raw,|ctx|caption_backdrop(ctx,false,contrast));
            assert_eq!(current().unwrap(),expected);
        }
    }
    fn area(x:f32,y:f32,w:f32,h:f32,scale:f32)->Area{Area{rect:Rect::from_min_size(egui::pos2(x,y),egui::vec2(w,h)),scale}}
    #[test]
    fn settings_window_restoration_fits_current_monitors_and_dpi(){
        let screens=[area(0.0,0.0,1920.0,1040.0,1.0),area(-2560.0,-400.0,2560.0,1400.0,1.5)];
        let saved=Placement{position:[-2200.0,-200.0],size:[900.0,600.0]};
        let restored=fit(saved,&screens,egui::vec2(16.0,40.0)).unwrap();assert_eq!(restored.placement,saved);assert_eq!(restored.scale,1.5);
        let moved=fit(saved,&screens[..1],egui::vec2(16.0,40.0)).unwrap();assert_eq!(moved.placement.position,[0.0,0.0]);
        for scale in [1.0,1.25,1.5,2.0]{
            let screen=area(100.0,50.0,1366.0,700.0,scale);
            let fit=fit(Placement{position:[1400.0,700.0],size:[3000.0,2000.0]},&[screen],egui::vec2(16.0,40.0)).unwrap();
            let p=Pos2::from(fit.placement.position);let end=p+(Vec2::from(fit.placement.size)+egui::vec2(16.0,40.0))*scale;
            assert!(screen.rect.contains(p)&&end.x<=screen.rect.right()+0.1&&end.y<=screen.rect.bottom()+0.1);
        }
        for size in [[f32::NAN,600.0],[900.0,-1.0]]{assert!(fit(Placement{size,..saved},&screens,Vec2::ZERO).is_none());}
    }
    #[test]
    fn settings_window_commands_use_target_screen_scale_without_resizing_the_root(){
        let ctx=egui::Context::default();let id=egui::ViewportId::from_hash_of("settings-restore-test");
        let state=State{path:None,current:Some(Placement{position:[-2000.0,0.0],size:[900.0,600.0]}),..Default::default()};
        let raw=egui::RawInput{viewport_id:id,viewports:std::iter::once((id,egui::ViewportInfo{native_pixels_per_point:Some(1.0),..Default::default()})).collect(),..Default::default()};
        let output=ctx.run(raw,|ctx|assert!(state.restore_in(ctx,&[area(-2560.0,-400.0,2560.0,1400.0,1.5)])));
        let commands=&output.viewport_output[&id].commands;
        assert!(commands.iter().any(|command|matches!(command,egui::ViewportCommand::InnerSize(size) if *size==egui::vec2(1350.0,900.0))));
        assert!(commands.iter().any(|command|matches!(command,egui::ViewportCommand::OuterPosition(position) if *position==egui::pos2(-2000.0,0.0))));
        assert!(!output.viewport_output.get(&egui::ViewportId::ROOT).is_some_and(|v|v.commands.iter().any(|command|matches!(command,egui::ViewportCommand::InnerSize(_)))));
    }
    #[test]
    fn settings_window_records_normal_geometry_and_writes_only_at_close(){
        let path=std::env::temp_dir().join(format!("daozai-settings-window-{}.json",std::process::id()));
        let mut state=State{path:Some(path.clone()),..Default::default()};assert!(state.open());assert!(!state.open());
        let ctx=egui::Context::default();let id=egui::ViewportId::from_hash_of("settings-memory-test");
        let observe=|state:&mut State,minimized,maximized|{
            let raw=egui::RawInput{viewport_id:id,screen_rect:Some(Rect::from_min_size(Pos2::ZERO,egui::vec2(800.0,600.0))),viewports:std::iter::once((id,egui::ViewportInfo{native_pixels_per_point:Some(1.5),inner_rect:Some(Rect::from_min_size(egui::pos2(0.0,0.0),egui::vec2(800.0,600.0))),outer_rect:Some(Rect::from_min_size(egui::pos2(-1000.0,80.0),egui::vec2(816.0,640.0))),minimized:Some(minimized),maximized:Some(maximized),..Default::default()})).collect(),..Default::default()};
            let _=ctx.run(raw,|ctx|state.observe(ctx));
        };
        observe(&mut state,false,false);let normal=state.current;assert_eq!(normal.unwrap().position,[-1500.0,120.0]);assert!(!path.exists());
        observe(&mut state,true,false);observe(&mut state,false,true);assert_eq!(state.current,normal);
        state.close();let bytes=std::fs::read(&path).unwrap();assert_eq!(serde_json::from_slice::<Placement>(&bytes).unwrap(),normal.unwrap());
        assert_eq!(State::load_at(path.clone()).saved,normal,"重启后应读回原始普通窗口位置与大小");
        state.close();assert_eq!(std::fs::read(&path).unwrap(),bytes);std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn invalid_window_records_fall_back_without_rewriting_them(){
        let path=std::env::temp_dir().join(format!("daozai-invalid-window-{}.json",std::process::id()));
        for bytes in [b"invalid".to_vec(),b"{\"position\":[0,0],\"size\":[-1,560]}".to_vec(),vec![b' ';4097]]{
            std::fs::write(&path,&bytes).unwrap();let state=State::load_at(path.clone());assert!(state.saved.is_none());drop(state);
            assert_eq!(std::fs::read(&path).unwrap(),bytes);
        }
        std::fs::remove_file(path).unwrap();
    }
}
