// V3.0.5 compatibility fixtures; see LICENSE.
#[cfg(test)]
mod shift_slack_tests {
    use super::*;
    use crate::model::Dock;

    fn slack(bounds:Bounds,dock:Dock,scale:f32,offset:f32)->(i32,i32){
        let half=if dock.is_side() {crate::side_dock::SIDE_HALF_EXTENT} else {ISLAND_HALF_EXTENT};
        shift_slack(bounds,scale,half,offset,dock)
    }

    fn limits(m:Bounds,dock:Dock)->(f64,f64){
        if dock.is_side() {(m.top as f64,m.bottom as f64)} else {(m.left as f64,m.right as f64)}
    }

    #[test]
    fn centered_island_has_the_same_room_on_both_sides(){
        let m=Bounds{left:0,top:0,right:1920,bottom:1080};
        for scale in [1.0,1.25,1.5,2.0] {
            let (back,forth)=slack(m,Dock::Top,scale,0.0);
            assert_eq!(back,forth,"居中时两侧余量相同：{scale}");
            assert_eq!(back,island_travel(m,scale).floor() as i32,"余量应等于可移动范围");
        }
    }

    #[test]
    fn pushing_the_island_to_the_edge_leaves_no_room_outwards(){
        let m=Bounds{left:0,top:0,right:1920,bottom:1080};
        let (back,forth)=slack(m,Dock::Top,1.0,1.0);
        assert_eq!(forth,0,"拉到最右后不能再往右挪，否则展开面板会被裁掉");
        let (back,forth)=slack(m,Dock::Top,1.0,-1.0);
        assert_eq!(back,0,"拉到最左后不能再往左挪");
        assert!(forth>0);
    }

    #[test]
    fn narrow_screens_have_no_room_at_all(){
        assert_eq!(slack(Bounds{left:0,top:0,right:480,bottom:900},Dock::Top,1.0,0.0),(0,0),"宽度不够放展开面板时不挪");
        assert_eq!(slack(Bounds{left:0,top:0,right:1920,bottom:300},Dock::Left,1.0,0.0),(0,0),"高度不够放展开面板时不挪");
    }

    #[test]
    fn side_docks_measure_the_vertical_axis(){
        let m=Bounds{left:0,top:0,right:1920,bottom:1080};
        for dock in [Dock::Left,Dock::Right] {
            let (back,forth)=slack(m,dock,1.0,0.0);
            assert_eq!((back,forth),((540.0-crate::side_dock::SIDE_HALF_EXTENT) as i32,(540.0-crate::side_dock::SIDE_HALF_EXTENT) as i32));
            assert_eq!(slack(m,dock,1.0,1.0).1,0,"贴到最下后不能再往下挪");
        }
    }

    #[test]
    fn any_offset_and_scale_keeps_the_panel_on_screen(){
        let monitors=[
            Bounds{left:0,top:0,right:2560,bottom:1440},
            Bounds{left:-2560,top:0,right:0,bottom:1440},
            Bounds{left:0,top:0,right:3840,bottom:2160},
            Bounds{left:0,top:0,right:1366,bottom:768},
        ];
        for m in monitors {
            for dock in Dock::ALL {
                for scale in [1.0,1.25,1.5,2.0] {
                    for offset in [-1.0,-0.6,0.0,0.6,1.0] {
                        let (back,forth)=slack(m,dock,scale,offset);
                        assert!(back>=0 && forth>=0,"余量不能为负：{m:?} {dock:?} {scale} {offset}");
                        let half=if dock.is_side() {crate::side_dock::SIDE_HALF_EXTENT} else {ISLAND_HALF_EXTENT} as f64*scale as f64;
                        let (low,high)=limits(m,dock);
                        let travel=((high-low)/2.0-half).max(0.0);
                        let center=(low+high)/2.0+travel*offset as f64;
                        assert!(center-half-back as f64>=low-1.0,"向小坐标挪不能越界：{m:?} {dock:?} {scale} {offset}");
                        assert!(center+half+forth as f64<=high+1.0,"向大坐标挪不能越界");
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod bottom_dock_tests {
    use super::*;
    use crate::model::Dock;

    fn screen(bounds:Bounds, work:Bounds, auto_bottom:usize)->Display {
        Display{id:"屏幕".into(),label:String::new(),bounds,work,auto_bottom,primary:bounds.left==0,dpi:144}
    }

    #[test]
    fn persistent_taskbar_anchors_to_work_area_at_every_island_size() {
        let bounds=Bounds{left:0,top:0,right:2560,bottom:1440};
        let display=screen(bounds,Bounds{bottom:1368,..bounds},0);
        for scale in [1.0,1.5,2.0] {
            let b=display.dock_bounds(Dock::Bottom,false);
            let (_,y)=horizontal_origin(b,Dock::Bottom,scale,0.8).unwrap();
            assert_eq!(y+(crate::app::WIN_H*scale).round() as i32,1368);
        }
    }

    #[test]
    fn autohide_reserves_trigger_strip_and_detects_partial_reveal() {
        let bounds=Bounds{left:0,top:0,right:2560,bottom:1440};
        let display=screen(bounds,Bounds{bottom:1438,..bounds},1);
        let edge=display.resting_bottom_edge();
        assert_eq!(edge,1435);
        for (top,overlap) in [(1438,false),(edge,false),(edge-1,true),(1368,true),(1438,false)] {
            assert_eq!(display.bottom_bar_overlaps(Bounds{top,bottom:top+72,..bounds}),overlap);
        }
        assert!(!display.bottom_bar_overlaps(Bounds{left:-1920,right:0,top:1368,bottom:1440}));
    }

    #[cfg(windows)]
    #[test]
    fn bottom_dock_follows_taskbar_on_every_reveal_and_retraction() {
        use windows::{core::w,Win32::UI::WindowsAndMessaging::*};
        let work=connected().into_iter().find(|d|d.primary).unwrap().work;
        // 用临时原生栏覆盖一小段测试边界，验证窗口显隐与真实命中，无需修改系统任务栏。
        let b=Bounds{left:work.left+30,right:work.left+150,top:work.top,bottom:work.top+90};
        unsafe {
            let hwnd=CreateWindowExW(WS_EX_NOACTIVATE|WS_EX_TOOLWINDOW|WS_EX_TOPMOST,w!("BUTTON"),None,
                WS_POPUP,b.left,b.bottom-24,b.right-b.left,24,None,None,None,None).unwrap();
            let display=screen(b,b,hwnd.0 as usize);
            let _=ShowWindow(hwnd,SW_SHOWNOACTIVATE);
            let anchor=||{
                let bounds=display.dock_bounds(Dock::Bottom,false);
                let (_,y)=horizontal_origin(bounds,Dock::Bottom,1.5,0.0).unwrap();
                y+(crate::app::WIN_H*1.5).round() as i32
            };
            let mut anchors=vec![anchor()];
            for depth in [12,2,12,24] {
                SetWindowPos(hwnd,None,b.left,b.bottom-depth,0,0,SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE).unwrap();
                anchors.push(anchor());
            }
            let _=ShowWindow(hwnd,SW_HIDE);
            anchors.push(anchor());
            DestroyWindow(hwnd).unwrap();
            assert_eq!(anchors,[24,12,5,12,24,5].map(|depth|b.bottom-depth));
        }
    }

    #[test]
    fn secondary_without_taskbar_uses_its_own_physical_bottom() {
        let bounds=Bounds{left:-1920,top:-1080,right:0,bottom:0};
        let secondary=screen(bounds,bounds,0);
        let primary=screen(Bounds{left:0,top:0,right:2560,bottom:1440},Bounds{left:0,top:0,right:2560,bottom:1368},0);
        assert_eq!(primary.bottom_edge(),1368);
        let b=secondary.dock_bounds(Dock::Bottom,true);
        assert_eq!(b,bounds);
        let (x,y)=horizontal_origin(b,Dock::Bottom,1.5,0.0).unwrap();
        assert_eq!(y,-(crate::app::WIN_H*1.5).round() as i32);
        assert!(x<0);
    }
}

#[cfg(test)]
mod top_bar_tests {
    use super::*;
    fn display(bounds:Bounds,work_top:i32)->Display {Display{id:"d".into(),label:"d".into(),bounds,work:Bounds{top:work_top,..bounds},auto_bottom:0,primary:true,dpi:96}}
    #[test]
    fn avoiding_the_top_bar_starts_below_it_and_keeps_other_edges(){
        for (m,bar) in [(Bounds{left:0,top:0,right:1920,bottom:1080},28),(Bounds{left:-2560,top:-400,right:0,bottom:1040},42)] {
            let d=display(m,m.top+bar);
            assert_eq!(placement_bounds(&d,true),Bounds{top:m.top+bar,..m});
            assert_eq!(placement_bounds(&d,false),m,"关闭后回到屏幕顶边");
            let (x,y)=island_origin_offset(placement_bounds(&d,true),640.0,1.5,0.3).unwrap();
            assert_eq!((x,y-bar),island_origin_offset(m,640.0,1.5,0.3).unwrap(),"只下移，不改变水平位置");
        }
    }
    #[test]
    fn missing_or_unreasonable_work_areas_are_ignored(){
        let m=Bounds{left:0,top:0,right:1920,bottom:1080};
        for work_top in [0,-20,361,1080,2000] {assert_eq!(placement_bounds(&display(m,work_top),true),m,"{work_top}");}
        assert_eq!(placement_bounds(&display(m,360),true).top,360);
    }
}

#[cfg(test)]
mod side_tests {
    use super::*;
    use crate::model::Dock;
    #[test]
    fn side_canvas_hugs_the_edge_and_keeps_the_panel_on_screen(){
        for (m,scale) in [(Bounds{left:0,top:0,right:1920,bottom:1080},1.0),(Bounds{left:-2560,top:-400,right:0,bottom:1040},1.5)] {
            let canvas=(500.0,600.0);
            let (x,_)=side_origin(m,Dock::Left,canvas,150.0,scale,0.0).unwrap();assert_eq!(x,m.left);
            let (x,_)=side_origin(m,Dock::Right,canvas,150.0,scale,0.0).unwrap();assert_eq!(x+(500.0*scale) as i32,m.right);
            for offset in [-1.0,0.0,1.0,7.0] {
                let (_,y)=side_origin(m,Dock::Left,canvas,150.0,scale,offset).unwrap();
                let cy=y as f64+300.0*scale as f64;
                assert!(cy-150.0*scale as f64>=m.top as f64-1.0 && cy+150.0*scale as f64<=m.bottom as f64+1.0,"{m:?} {offset}");
            }
            let (_,center)=side_origin(m,Dock::Left,canvas,150.0,scale,0.0).unwrap();
            assert_eq!(center as f64+300.0*scale as f64,(m.top+m.bottom) as f64/2.0);
        }
        assert!(side_origin(Bounds{left:0,top:0,right:0,bottom:0},Dock::Left,(500.0,600.0),150.0,1.0,0.0).is_none());
    }
}

#[cfg(test)]
mod offset_tests {
    use super::*;
    #[test]
    fn centered_offset_matches_the_original_origin(){
        let m=Bounds{left:-2560,top:-400,right:0,bottom:1040};
        for scale in [1.0,1.25,1.5,2.0] {assert_eq!(island_origin_offset(m,640.0,scale,0.0),island_origin(m,640.0,scale));}
    }
    #[test]
    fn extreme_offsets_keep_the_expanded_panel_on_screen(){
        for (m,scale) in [
            (Bounds{left:0,top:0,right:1920,bottom:1080},1.0),
            (Bounds{left:-2560,top:-400,right:0,bottom:1040},1.5),
            (Bounds{left:1920,top:200,right:3840,bottom:1280},1.25*1.4),
        ] {
            for offset in [-1.0,1.0,-5.0,5.0] {
                let (x,_)=island_origin_offset(m,640.0,scale,offset).unwrap();
                let center=x as f64+320.0*scale as f64;
                let half=(ISLAND_HALF_EXTENT*scale) as f64;
                assert!(center-half>=m.left as f64-1.0 && center+half<=m.right as f64+1.0,"{m:?} {scale} {offset}");
            }
            let left=island_origin_offset(m,640.0,scale,-1.0).unwrap().0;
            let right=island_origin_offset(m,640.0,scale,1.0).unwrap().0;
            let center=island_origin(m,640.0,scale).unwrap().0;
            assert!(left<center && center<right);
            assert!(((center-left)-(right-center)).abs()<=1,"左右对称");
        }
    }
    #[test]
    fn wider_horizontal_island_and_oled_shift_fit_mixed_dpi_monitors() {
        use crate::model::Dock;
        for (bounds, scale) in [
            (Bounds {left:-2501,top:-400,right:-1,bottom:1040}, 1.25),
            (Bounds {left:-1,top:200,right:1920,bottom:1280}, 1.75),
        ] {
            let width = 931.0_f32;
            let physical_width = (width * scale).round() as i32;
            for dock in [Dock::Top, Dock::Bottom] {
                let left = horizontal_origin_for_width(bounds, dock, scale, -1.0, width).unwrap();
                let right = horizontal_origin_for_width(bounds, dock, scale, 1.0, width).unwrap();
                assert_eq!(left.0, bounds.left);
                assert_eq!(right.0 + physical_width, bounds.right);
                assert_eq!(left.1, right.1);
                assert_eq!(left.1, horizontal_origin(bounds, dock, scale, 0.0).unwrap().1);
                let centered = horizontal_origin_for_width(bounds, dock, scale, 0.0, width).unwrap().0;
                assert!(((centered-left.0)-(right.0-centered)).abs() <= 1);
                let half = horizontal_half_extent(width);
                assert_eq!(shift_slack(bounds, scale, half, -1.0, dock).0, 0);
                assert_eq!(shift_slack(bounds, scale, half, 1.0, dock).1, 0);
                let original_x = island_origin_offset(bounds, crate::app::WIN_W, scale, 1.0).unwrap().0;
                assert_eq!(horizontal_origin_for_width(bounds, dock, scale, 1.0, crate::app::WIN_W),
                           Some((original_x, left.1)));
            }
        }
        let narrow = Bounds {left:-500,top:0,right:0,bottom:900};
        assert_eq!(
            horizontal_origin_for_width(narrow, Dock::Top, 1.5, -1.0, 931.0),
            horizontal_origin_for_width(narrow, Dock::Top, 1.5, 1.0, 931.0),
        );
    }
    #[test]
    fn narrow_screens_and_bad_values_stay_centered(){
        let narrow=Bounds{left:0,top:0,right:400,bottom:800};
        assert_eq!(island_travel(narrow,1.5),0.0);
        assert_eq!(island_origin_offset(narrow,640.0,1.5,1.0),island_origin(narrow,640.0,1.5));
        let m=Bounds{left:0,top:0,right:1920,bottom:1080};
        assert_eq!(island_origin_offset(m,640.0,1.0,f32::NAN),island_origin(m,640.0,1.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test] fn connected_displays_have_valid_bounds_and_distinct_ids(){
        let displays=connected();
        for (i,display) in displays.iter().enumerate(){
            println!("{}：{:?}",display.label,display.bounds);
            assert!(!display.id.is_empty());assert!(island_origin(display.bounds,640.0,1.0).is_some());
            assert!(!displays[..i].iter().any(|d|d.id==display.id));
        }
        if !displays.is_empty(){assert_eq!(displays.iter().filter(|d|d.primary).count(),1);}
    }
    #[test] fn display_selection_survives_reordering_disconnect_and_reconnect(){
        let primary=Display{id:"internal".into(),label:"内屏".into(),bounds:Bounds{left:0,top:0,right:1920,bottom:1080},work:Bounds{left:0,top:0,right:1920,bottom:1080},auto_bottom:0,primary:true,dpi:96};
        let external=Display{id:"external".into(),label:"外屏".into(),bounds:Bounds{left:-2560,top:-400,right:0,bottom:1040},work:Bounds{left:-2560,top:-400,right:0,bottom:1040},auto_bottom:0,primary:false,dpi:144};
        for displays in [vec![primary.clone(),external.clone()],vec![external.clone(),primary.clone()]] {
            assert_eq!(selected(&displays,"").unwrap().id,"internal");
            let target=selected(&displays,"external").unwrap();assert_eq!(target.id,"external");
            assert_eq!(island_origin(target.bounds,640.0,1.5),Some((-1760,-400)));
        }
        assert_eq!(selected(&[primary.clone()],"external").unwrap().id,"internal");
        assert_eq!(selected(&[primary,external],"external").unwrap().id,"external");
        assert!(selected(&[],"external").is_none());
    }
    #[test] fn real_origins_and_dpi_center_only_the_island(){
        for (m,scale,want) in [
            (Bounds{left:0,top:0,right:1920,bottom:1080},1.0,(640,0)),
            (Bounds{left:-2560,top:-400,right:0,bottom:1040},1.5,(-1760,-400)),
            (Bounds{left:300,top:-1440,right:2860,bottom:0},2.0,(940,-1440)),
            (Bounds{left:1920,top:200,right:3840,bottom:1280},1.25,(2480,200)),
        ] {assert_eq!(island_origin(m,640.0,scale),Some(want));}
    }
    #[test] fn changing_primary_unplugging_and_dpi_recompute_without_stale_state(){
        let a=Bounds{left:0,top:0,right:1920,bottom:1080};
        let b=Bounds{left:-2560,top:0,right:0,bottom:1440};
        assert_ne!(island_origin(a,640.0,1.0),island_origin(b,640.0,1.5));
        assert_eq!(island_origin(a,640.0,1.0),Some((640,0)));
        assert_eq!(island_origin(a,640.0,2.0),Some((320,0)));
        assert_eq!(island_origin(a,640.0,f32::NAN),None);
    }
}

#[cfg(test)]
mod fullscreen_tests {
    use super::*;
    #[test]
    fn fullscreen_on_another_monitor_keeps_island_visible(){
        let primary=Bounds{left:0,top:0,right:1920,bottom:1080};
        for secondary in [Bounds{left:-2560,top:0,right:0,bottom:1440},Bounds{left:1920,top:-200,right:4480,bottom:1240},Bounds{left:0,top:-1440,right:2560,bottom:0}] {
            assert!(!hide_for_fullscreen(true,Some(secondary),Some(primary)));
            assert!(!hide_for_fullscreen(true,Some(primary),Some(secondary)));
            assert!(hide_for_fullscreen(true,Some(secondary),Some(secondary)));
        }
        assert!(hide_for_fullscreen(true,Some(primary),Some(primary)));
        assert!(!hide_for_fullscreen(false,Some(primary),Some(primary)));
        assert!(!hide_for_fullscreen(true,None,Some(primary)));
        assert!(!hide_for_fullscreen(true,None,None));
        assert!(!hide_for_fullscreen(true,Some(primary),None));
    }
}
