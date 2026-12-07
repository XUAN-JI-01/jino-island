#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quota_double_ring_gap_stays_constant_when_one_ring_is_full_or_empty() {
        let ctx = egui::Context::default();
        ctx.tessellation_options_mut(|options| options.feathering = false);
        let center = egui::pos2(50.0, 50.0);
        let colors = [Color32::RED, Color32::GREEN];
        for (size, expected) in [(27.0, 1.5), (70.0, 3.0)] {
            for remaining in [[0.0, 50.0], [100.0, 50.0], [50.0, 0.0], [50.0, 100.0]] {
                let output = ctx.run(egui::RawInput::default(), |ctx| {
                    egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                        let card = Card::new(ui, egui::Pos2::ZERO, ui.max_rect());
                        quota_rings(&card, center.x, center.y, size, colors, remaining.into_iter());
                    });
                });
                let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
                let bounds = |index: usize| {
                    let color = colors[index];
                    let color = if remaining[index] == 0.0 {
                        crate::paint::mix(color, Color32::BLACK, 0.8)
                    } else {
                        color
                    };
                    primitives.iter().filter_map(|part| match &part.primitive {
                        egui::epaint::Primitive::Mesh(mesh) => Some(&mesh.vertices),
                        _ => None,
                    }).flatten().filter(|vertex| {
                        vertex.color == color && vertex.pos.x > center.x && (vertex.pos.y - center.y).abs() < 0.001
                    }).map(|vertex| vertex.pos.x).fold(
                        (f32::INFINITY, f32::NEG_INFINITY),
                        |(min, max), x| (min.min(x), max.max(x)),
                    )
                };
                let gap = bounds(0).0 - bounds(1).1;
                assert!((gap - expected).abs() < 0.01, "环大小 {size}，剩余 {remaining:?}，间距 {gap}，应为 {expected}");
            }
        }
    }


    #[test] fn api_details_include_third_window_tools_and_resets(){
        let w=|label:&str|quota::Window{label:label.into(),seconds:None,remaining:0.0,reset:Some(4102444800),amount:None};
        let snapshot=Snapshot{windows:vec![w("滚动"),w("本周"),w("本月")],extra:vec![w("工具额度")],..Default::default()};
        let detail=snapshot_details(&snapshot);for label in ["滚动","本周","本月","工具额度"]{assert!(detail.contains(label));}assert!(detail.contains("重置"));
    }
    #[test]
    fn claude_local_quota_displays_only_recorded_reset_times(){
        let now=chrono::Local::now();let id="local-fixture".to_string();
        let account=Account{id:id.clone(),provider:Provider::Claude,alias:"离线账号".into(),source:"fixture/daozai-usage.json".into(),slot:Some(format!("statusline-v2-{}","a".repeat(64))),enabled:true,pinned:true};
        let mut state=State::default();state.config.accounts.push(account.clone());
        let window=quota::Window{label:"5 小时".into(),seconds:Some(18000),remaining:37.5,reset:None,amount:None};
        let snapshot=Snapshot{at:now.timestamp(),windows:vec![window.clone()],..Default::default()};
        state.receive(quota::Event{id:id.clone(),result:Ok(snapshot.clone())});
        assert_eq!(reset_text(window.reset,&now),"重置时间未知");
        assert_eq!(state.rows[&id].as_ref().unwrap().windows[0],window);
        let later=now+chrono::Duration::minutes(11);
        assert_eq!(reset_text(window.reset,&later),"重置时间未知");
        assert_eq!(state.rows[&id].as_ref().unwrap().windows[0].remaining,37.5,"缺少重置时间不能影响额度百分比");
        let actual=quota::Window{reset:Some(now.timestamp()+1200),remaining:20.0,..window.clone()};
        assert_ne!(reset_text(actual.reset,&now),"重置时间未知");
        state.receive(quota::Event{id:id.clone(),result:Ok(Snapshot{windows:vec![actual.clone()],..snapshot})});
        assert_eq!(state.rows[&id].as_ref().unwrap().windows[0],actual,"本地更新仍应正常生效");
    }
    #[test]
    fn claude_local_records_do_not_restore_old_online_snapshots_or_claim_a_new_update(){
        let path=std::env::temp_dir().join(format!("daozai-claude-cache-{}.json",std::process::id()));
        let mut config=Config::default();let id="claude-local".to_string();config.accounts.push(Account{id:id.clone(),provider:Provider::Claude,alias:"Claude".into(),source:"code/daozai-usage.json".into(),slot:Some(format!("statusline-v2-{}","b".repeat(64))),enabled:true,pinned:true});
        let at=chrono::Utc::now().timestamp()-3600;let snapshot=Snapshot{at,windows:vec![quota::Window{label:"5 小时".into(),seconds:Some(18000),remaining:72.0,reset:None,amount:None}],..Default::default()};
        std::fs::write(&path,serde_json::json!({&id:{"provider":"Claude","slot":"fixture","snapshot":snapshot}}).to_string()).unwrap();
        let mut state=State::restore(config.clone(),path.clone());assert!(state.rows.is_empty(),"迁移后不能把旧联网缓存显示为本地数据");
        state.receive(quota::Event{id:id.clone(),result:Ok(snapshot)});assert!(state.stale[&id].contains("本地记录较旧"));
        let restored=State::restore(config,path.clone());assert_eq!(restored.rows[&id].as_ref().unwrap().at,at,"读取缓存不能刷新官方记录时间");std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn claude_verified_history_survives_client_exit_and_island_restart(){
        let path=std::env::temp_dir().join(format!("daozai-claude-exit-{}.json",std::process::id()));let mut config=Config::default();let id="claude-closed".to_string();config.accounts.push(Account{id:id.clone(),provider:Provider::Claude,alias:"Claude".into(),source:"code/daozai-usage.json".into(),slot:Some(format!("statusline-v2-{}","c".repeat(64))),enabled:true,pinned:true});
        let at=chrono::Utc::now().timestamp()-60;let snapshot=Snapshot{at,windows:vec![quota::Window{label:"本周".into(),seconds:Some(604800),remaining:16.0,reset:Some(at+86400),amount:None}],..Default::default()};
        let mut state=State::restore(config.clone(),path.clone());state.receive(quota::Event{id:id.clone(),result:Ok(snapshot.clone())});state.receive(quota::Event{id:id.clone(),result:Err("客户端已关闭，等待新记录".into())});assert_eq!(state.rows[&id].as_ref().unwrap().windows,snapshot.windows);assert!(state.stale.contains_key(&id));
        let mut restarted=State::restore(config,path.clone());assert_eq!(restarted.rows[&id].as_ref().unwrap().windows,snapshot.windows);restarted.receive(quota::Event{id:id.clone(),result:Err("等待新记录".into())});assert_eq!(restarted.rows[&id].as_ref().unwrap().windows,snapshot.windows);assert_eq!(restarted.rows[&id].as_ref().unwrap().at,at);std::fs::remove_file(path).unwrap();
    }
    #[test] fn compact_points_round_to_tenths_without_touching_details(){
        for (n,expected) in [(-0.0,"0"),(0.04,"0"),(9.24,"9.2"),(994.0,"994"),(994.01,"994"),(994.5,"994.5"),(999.96,"1k"),(1000.0,"1k"),(1053.0,"1.1k"),(3331.61,"3.3k"),(1_000_000.0,"1M")]{
            assert_eq!(resident_points(n),expected);
        }
        assert_eq!(crate::jimeng::amount(3331.61),"3,331.61");
        assert_eq!(crate::jimeng::amount(1053.0),"1,053");
    }
    #[test] fn side_amounts_stay_short(){
        for (value,symbol,expected) in [(4.18,"¥","¥4.1"),(999.9,"¥","¥999"),(9999.0,"¥","¥9.99k"),(28560.0,"","2.85万"),(123456.7,"¥","¥12.3万"),
            (1234567.8,"¥","¥123万"),(99999999.0,"¥","¥0.99亿"),(12345678901.0,"","123亿"),(-12.5,"¥","-¥12.5"),(0.0,"","0"),(0.04,"¥","¥0")] {
            assert_eq!(side_amount(value,symbol),expected,"{value}");
        }
        assert!(side_amount(f64::NAN,"¥").contains("--"));
    }
    #[test] fn deepseek_missing_balance_distinguishes_loading_and_failure(){
        let account=Account{id:"test".into(),alias:"DeepSeek".into(),provider:Provider::DeepSeek,source:Default::default(),slot:None,enabled:true,pinned:true};
        let mut state=State::default();assert!(state.balance_loading(&account));assert!(state.balance_text("test").is_none());
        state.rows.insert("test".into(),Err("无法连接".into()));assert!(!state.balance_loading(&account));assert!(state.balance_text("test").is_none());
        state.busy.insert("test".into());assert!(state.balance_loading(&account));
    }
    #[test] fn zcode_badge_has_clear_corners_and_a_visible_edge(){
        let icon=egui_extras::image::load_svg_bytes_with_size(include_bytes!("../../assets/ai-icons/zcode.svg"),Some(egui::load::SizeHint::Size(26,26))).unwrap();
        for (x,y) in [(3,3),(22,3),(3,22),(22,22)] {assert_eq!(icon[(x,y)].a(),0);}
        assert!(icon[(13,1)].a()>180);
        assert!(icon.pixels.iter().filter(|p|p.r()>230&&p.a()>240).count()>35);
    }
    #[test] fn relay_key_icons_remain_visible_in_light_skins(){
        let ctx=egui::Context::default();
        for provider in [Provider::NewApi,Provider::OneApi,Provider::Sub2Api]{
            let texture=logo_texture(&ctx,provider,24).unwrap();
            for palette in [crate::skin_paint::CREAM,crate::skin_paint::GLASS_LIGHT]{
                let mut mesh=egui::Mesh::with_texture(texture.id());
                mesh.add_rect_with_uv(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(24.0,24.0)),egui::Rect::from_min_max(egui::Pos2::ZERO,egui::pos2(1.0,1.0)),Color32::WHITE);
                let mut shape=egui::Shape::mesh(mesh);crate::skin_paint::recolor(&mut shape,&palette);
                if let egui::Shape::Mesh(mesh)=shape{assert!(mesh.vertices.iter().all(|v|v.color.r()<80),"浅色皮肤上的钥匙应跟随文字变深");}else{panic!("应绘制钥匙纹理");}
            }
        }
    }
    #[test] fn deepseek_badge_keeps_brand_blue_in_every_skin(){
        use crate::model::Skin;
        for skin in [Skin::Classic,Skin::Cream,Skin::GlassLight,Skin::GlassDark]{
            let image=egui_extras::image::load_svg_bytes_with_size(deepseek_badge_svg(skin).as_bytes(),Some(egui::load::SizeHint::Size(100,100))).unwrap();
            assert!(image.pixels.iter().any(|p|*p==Color32::from_rgb(77,107,254)));
            let id=egui::TextureId::User(0xDEE5);crate::skin_paint::mark_monochrome(id);crate::skin_paint::mark_colored(id);
            let mut mesh=egui::Mesh::with_texture(id);mesh.add_rect_with_uv(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(24.0,24.0)),egui::Rect::from_min_max(egui::Pos2::ZERO,egui::pos2(1.0,1.0)),Color32::WHITE);
            let mut shape=egui::Shape::mesh(mesh);crate::skin_paint::recolor(&mut shape,&crate::skin_paint::CREAM);
            if let egui::Shape::Mesh(mesh)=shape{assert!(mesh.vertices.iter().all(|v|v.color==Color32::WHITE));}else{panic!("徽标应保留纹理");}
        }
    }
    #[test]
    #[ignore="只读验证本机已启用账号冷启动时可恢复额度"]
    fn quota_live_cold_start(){
        let state=State::restore(Config::load(),crate::model::config_dir().join("ai-quota-cache.json"));
        let enabled:Vec<_>=state.config.accounts.iter().filter(|a|a.enabled).collect();
        assert!(!enabled.is_empty());
        for a in enabled {
            assert!(matches!(state.rows.get(&a.id),Some(Ok(_))),"{} 缺少上次记录",a.provider.name());
            assert!(state.stale.contains_key(&a.id));
            println!("{} 已从磁盘恢复",a.provider.name());
        }
    }
    #[test] fn restart_restores_last_balance_only_for_the_bound_account(){
        let path=std::env::temp_dir().join(format!("daozai-quota-restart-{}.json",std::process::id()));
        let mut config=Config::default();
        let id=config.connect_deepseek("fixture".into(),"测试账号".into());
        let mut state=State::restore(config.clone(),path.clone());
        let snapshot=quota::deepseek::parse(&serde_json::json!({"is_available":true,"balance_infos":[{"currency":"CNY","total_balance":"2000","granted_balance":"0","topped_up_balance":"2000"}]})).unwrap();
        let expected=snapshot.wallet.as_ref().unwrap().primary().compact();
        state.receive(quota::Event{id:id.clone(),result:Ok(snapshot)});
        let mut restored=State::restore(config.clone(),path.clone());
        assert_eq!(restored.balance_text(&id).as_deref(),Some(expected.as_str()));
        assert!(restored.stale.contains_key(&id));
        restored.receive(quota::Event{id:id.clone(),result:Err("浏览器未启动".into())});
        assert_eq!(restored.balance_text(&id).as_deref(),Some(expected.as_str()));
        config.accounts[0].slot=Some("不同账号".into());
        assert!(State::restore(config,path.clone()).rows.is_empty());
        std::fs::remove_file(path).unwrap();
    }
    #[test] fn deepseek_refresh_failure_keeps_balance_until_success(){
        let mut state=State::default();let id=state.config.connect_deepseek("test".into(),"DeepSeek".into());
        let snapshot=quota::deepseek::parse(&serde_json::json!({"is_available":true,"balance_infos":[{"currency":"CNY","total_balance":"12800.00","granted_balance":"800","topped_up_balance":"12000"}]})).unwrap();
        state.receive(quota::Event{id:id.clone(),result:Ok(snapshot.clone())});state.receive(quota::Event{id:id.clone(),result:Err("连接失败".into())});
        assert_eq!(state.rows[&id].as_ref().unwrap().wallet.as_ref().unwrap().primary().total,12800.0);assert!(state.stale.contains_key(&id));
        state.receive(quota::Event{id:id.clone(),result:Ok(snapshot)});assert!(!state.stale.contains_key(&id));
    }

    use chrono::TimeZone;
    #[test]
    fn quota_logo_matches_screen_pixels_at_each_display_scale(){
        for scale in [1.0,1.25,1.5,1.75,2.0] {
            let ctx=egui::Context::default();egui_extras::install_image_loaders(&ctx);
            for provider in Provider::ALL {for size in [10.0,12.0,20.0,24.0] {
                let raw=egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(120.0,80.0))),viewports:std::iter::once((egui::ViewportId::ROOT,egui::ViewportInfo{native_pixels_per_point:Some(scale),..Default::default()})).collect(),..Default::default()};
                let output=ctx.run(raw,|ctx|{egui::CentralPanel::default().frame(egui::Frame::new()).show(ctx,|ui|{
                    let c=Card::new(ui,egui::pos2(0.37,0.21),ui.max_rect());logo(&c,provider,32.25,32.5,size);
                });});
                let mesh=output.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Mesh(mesh)=>Some(mesh),_=>None}).expect("应绘制厂商图标");
                let image=&output.textures_delta.set.iter().find(|(id,_)|*id==mesh.texture_id).expect("不同尺寸应各自生成纹理").1.image;
                let pixels=(size*scale).round() as usize;
                assert_eq!(image.size(),[pixels,pixels],"图标应按屏幕像素生成，厂商={}，缩放={scale}",provider.name());
                for v in &mesh.vertices {
                    assert!((v.pos.x*scale-(v.pos.x*scale).round()).abs()<0.001 && (v.pos.y*scale-(v.pos.y*scale).round()).abs()<0.001,"图标边界应对齐物理像素");
                }
                if let egui::ImageData::Color(image)=image {
                    if provider==Provider::Doubao{
                        assert!(image.pixels.iter().any(|pixel|pixel.a()>150&&pixel.b()>pixel.r().saturating_add(20)),"豆包头像应保留官方原始配色");
                        assert!(image.pixels.iter().any(|pixel|pixel.a()==0),"豆包头像应保留透明底");
                    }else if provider==Provider::MiniMax{
                        let original=egui_extras::image::load_svg_bytes_with_size(include_bytes!("../../assets/ai-icons/minimax.svg"),Some(egui::load::SizeHint::Size(pixels as u32,pixels as u32))).unwrap();
                        assert_eq!(image.pixels,original.pixels,"MiniMax 应保留品牌颜色和透明边缘");
                    }else{for pixel in &image.pixels {let expected=if keeps_brand_color(provider){*pixel}else if provider==Provider::DeepSeek{Color32::from_rgba_unmultiplied(77,107,254,pixel.a())}else{Color32::from_white_alpha(pixel.a())};assert_eq!(*pixel,expected,"标识颜色与透明边缘应保持一致");}}
                }
            }}
        }
    }
    #[test]
    fn antigravity_quota_details_keep_inactive_windows_and_ai_credits(){
        let window=|label:&str,remaining:f32,seconds:i64|quota::Window{
            label:label.into(),seconds:Some(seconds),remaining,reset:None,amount:None,
        };
        let snapshot=Snapshot{
            windows:vec![window("Gemini · 5 小时",76.0,18000),window("Gemini · 每周",0.1,604800)],
            extra:vec![window("Argon · 每周",0.0,604800)],
            antigravity:Some(quota::antigravity::Details{
                credits:Some(12.5),
                unavailable:vec![
                    quota::antigravity::UnavailableWindow{label:"Claude / GPT · 5 小时".into(),reset:None,disabled:true},
                    quota::antigravity::UnavailableWindow{label:"Claude / GPT · 每周".into(),reset:None,disabled:false},
                ],
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(snapshot.rings().iter().map(|row|row.label.as_str()).collect::<Vec<_>>(),["Argon · 每周","Gemini · 每周"]);
        let details=snapshot_details(&snapshot);
        for row in ["Gemini · 5 小时：剩余 76%","Gemini · 每周：剩余 <1%","Argon · 每周：剩余 0%",
            "Claude / GPT · 5 小时：已停用","Claude / GPT · 每周：不可用","AI 积分：12.5","重置时间未知"]{
            assert!(details.contains(row),"缺少额度明细：{row}");
        }
        let status=Snapshot{antigravity:Some(quota::antigravity::Details{
            mode:Some(quota::antigravity::Mode::Enterprise),..Default::default()
        }),..Default::default()};
        assert_eq!(quota_summary(&status),"企业共享额度");
        assert!(status.rings().is_empty());
    }

    #[test]
    fn quota_reset_uses_local_calendar_dates_and_clock_times(){
        let now=chrono::Local.with_ymd_and_hms(2026,10,31,22,0,0).unwrap();
        for (parts,expected) in [
            ((2026,10,31,23,30),"今天 23:30 重置"),
            ((2026,11,1,9,0),"11月1日 09:00 重置"),
            ((2026,11,3,9,0),"11月3日 09:00 重置"),
            ((2027,1,1,9,0),"2027/1/1 09:00 重置"),
        ] {
            let (year,month,day,hour,minute)=parts;
            let at=chrono::Local.with_ymd_and_hms(year,month,day,hour,minute,0).unwrap().timestamp();
            assert_eq!(reset_text(Some(at),&now),expected);
        }
    }
    #[test]
    fn quota_reset_does_not_invent_missing_or_expired_times(){
        let now=chrono::Local.with_ymd_and_hms(2026,10,31,22,0,0).unwrap();
        assert_eq!(reset_text(None,&now),"重置时间未知");
        assert_eq!(reset_text(Some(i64::MAX),&now),"重置时间未知");
        assert_eq!(reset_text(Some(now.timestamp()),&now),"等待刷新");
        assert_eq!(reset_text(Some(now.timestamp()-1),&now),"等待刷新");
    }
}
