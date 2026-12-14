use crate::{app::App,dabai::Tab,extras::{setting_row,settings_card,settings_hint,settings_label,settings_segmented}};
use eframe::egui;
mod privacy;

const EXPRESSION_SCENES: [(&str, &str); 68] = [
    ("没有活动时，Jino安静地看着桌面。", "At rest between activities."),
    ("唤醒Jino。", "Wake Jino."),
    ("靠近它，或轻点和它打招呼。", "Approach or tap gently to say hello."),
    ("轻点 Jino 打招呼。", "Tap Jino gently."),
    ("把鼠标移近，Jino偶尔会这样欢迎你。", "One of its greetings as you approach."),
    ("AI 请求审批时，它会提醒你看一眼。", "An AI action needs your approval."),
    ("短时间内连续戳几下，它会皱起眼睛。", "Poke several times in quick succession."),
    ("无线设备电量告急时，它会着急。", "A wireless device is critically low on battery."),
    ("电量偏低时，它会担心。", "The battery runs low."),
    ("勾掉一条待办，它会为你高兴。", "Check off a task."),
    ("AI 正在处理主对话中的任务。", "An AI session is working."),
    ("一个新的 AI 任务开始准备。", "A new AI session gets ready."),
    ("开始一段番茄专注，它会陪你工作。", "Start a focus session."),
    ("播放音乐，它会随音乐眯起眼睛。", "Play music."),
    ("安静一阵后，它会闭眼打盹。", "It dozes after a quiet spell."),
    ("偶尔轻点问好，它会回你一个飞吻。", "One of its replies to a gentle tap."),
    ("轻点打招呼时，偶尔会得到这个调皮的回应。", "Sometimes a gentle tap gets a playful reply."),
    ("按住主页的Jino。", "Hold the portrait on Home."),
    ("靠近Jino时，偶尔会看到它害羞。", "Sometimes it gets shy when you approach."),
    ("确认已经起身，Jino会为你得意一下。", "Confirm that you stood up."),
    ("双击Jino，或完成今日饮水目标。", "Double-click Jino or reach your daily water goal."),
    ("AI 报错或文件收纳失败时，它会有点沮丧。", "An AI task or file transfer fails."),
    ("主对话回复完成，或一个专注时段结束。", "An AI reply or a focus session finishes."),
    ("记下一次喝水时，Jino会送出小饼干。", "Log a drink."),
    ("文件成功放进中转站时，它会送上礼物。", "A file arrives in the shelf."),
    ("它发现了新的未读消息。", "A new unread message arrives."),
    ("AI 等你回话。", "An AI session awaits input."),
    ("把文件拖向中转站，它会准备接住。", "Drag a file over the shelf."),
    ("番茄钟进入最后一分钟，或日程、待办到点。", "The final focus minute, a calendar alert or a due task."),
    ("接通电源或收到无线设备充电提示。", "Connect power or start charging a wireless device."),
    ("在它眼前快速往返晃动鼠标。", "Shake the pointer back and forth near its eyes."),
    ("让它安静待一会儿，再靠近看看。", "Leave it alone for a while."),
    ("靠近时，像素眼会扫描来访者。", "A scanning greeting as you approach."),
    ("睁圆两只眼睛，向你打招呼。", "Both eyes light up to greet you."),
    ("把鼠标移近，Jino 偶尔会和你碰拳。", "An occasional fist-bump greeting."),
    ("侧耳等你靠近。", "Listens as you approach."),
    ("轻点时有了新主意。", "An idea after a tap."),
    ("靠近或轻点时眨眼致意。", "Winks on approach or a tap."),
    ("被轻点时笑弯了眼。", "Smiles after a tap."),
    ("好奇地打量靠近的指针。", "Studies an approaching pointer."),
    ("安静一阵后打个哈欠，再打盹。", "Yawns shortly before a nap."),
    ("轻点时闭起笑眼回应。", "Acknowledges a tap."),
    ("偶尔偷瞄靠近的指针。", "Glances at an approaching pointer."),
    ("调低音量时，它侧过眼睛，像在细听。", "It leans closer to hear a quiet sound."),
    ("中等音量时，两只眼睛放松。", "Its eyes relax at a comfortable volume."),
    ("声音很大时，双眼一起眯紧。", "Both eyes squeeze at a loud sound."),
    ("静音时，双眼轻轻合上。", "Both eyes gently close on mute."),
    ("打开大写锁定时，双眼向上睁大。", "The eyes rise when Caps Lock is on."),
    ("切回小写，双眼落下并放松。", "The eyes settle when Caps Lock is off."),
    ("打开数字键时，它抬眼回应。", "Its eyes lift for the number pad."),
    ("关闭数字键时，视线放低。", "Its gaze lowers when the number pad is off."),
    ("网络恢复，两只眼睛笑起来。", "It smiles when the network reconnects."),
    ("网络中断，眉眼露出担心。", "Its eyes droop when disconnected."),
    ("拔掉电源时，眼睛放松下来。", "Its eyes relax on battery power."),
    ("切换输入语言时，视线转向一侧。", "It looks aside when the input language changes."),
    ("新设备连接，它眯起眼睛打招呼。", "It greets a newly connected device."),
    ("蓝牙设备断开时，它露出疑惑。", "It looks puzzled when a device disconnects."),
    ("来邮件时，它低头看向通知。", "It looks down to read incoming mail."),
    ("喝水全屏提醒。","A full-screen water reminder."),
    ("久坐全屏提醒。","Time to stretch."),
    ("午餐提醒，或随节拍抬眼。","At lunch or between beats."),
    ("下班烟花，或音乐中的亮眼瞬间。","At clock-out or during music."),
    ("安静时偶尔放松眼睛。","A quiet moment at rest."),
    ("留意靠近的鼠标或短暂专注。","Listens during a visit or focus session."),
    ("空闲时探头看看。","An inquisitive glance."),
    ("专注时停顿思考。","A thoughtful pause during focus."),
    ("回应轻触或跟着音乐微笑。","A smile during music or after a tap."),
    ("有人靠近时追随指针。","Eyes follow a visitor."),
];

impl App {
    pub(crate) fn agent_quota_controls(&mut self,ui:&mut egui::Ui) {
        let rows: Vec<_> = self.quota.config.sources(crate::quota::SourceList::Enabled, self.settings.dabai.jimeng_enabled).into_iter().map(|source| match source {
            crate::quota::QuotaSource::Jimeng => ("@jimeng".to_owned(), crate::tr!("即梦积分", "Jimeng credits").to_owned()),
            crate::quota::QuotaSource::Account(index) => {
                let account = &self.quota.config.accounts[index];
                let label = if account.alias.is_empty() { account.provider.name() } else { &account.alias };
                (account.id.clone(), label.to_owned())
            }
        }).collect();
        let mut changed=false;
        for (id,label) in rows{
            let hidden=&mut self.settings.dabai.hidden_agent_quotas;
            let mut shown=!hidden.contains(&id);
            if ui.push_id(&id,|ui|setting_row(ui,&label,"",&mut shown)).inner{
                hidden.retain(|key|key!=&id);if !shown{hidden.push(id);}changed=true;
            }
        }
        if changed{self.settings.save();ui.ctx().request_repaint_of(egui::ViewportId::ROOT);}
        if ui.button("添加或移除额度账户…").clicked(){self.open_feature_settings(6);ui.close_menu();}
    }
    pub(crate) fn agent_settings(&mut self,ui:&mut egui::Ui) {
        if self.desk.connections.is_none(){self.desk.detect_connections();}
        let connections=self.desk.connections.clone().unwrap_or_default();
        settings_card(ui,|ui|{
            setting_row(ui,"AI 状态感知","在岛上显示会话、待审批操作，让Jino的表情随会话变化。",&mut self.settings.dabai.agent);
        });
        if self.settings.dabai.agent{
            ui.horizontal_wrapped(|ui|{
                if ui.button("检测 / 修复接入").clicked(){self.desk.connect_detected(&self.settings.dabai);}
                ui.weak("在工具中运行一次任务即可验证接入。");
            });
        }
        self.mcp_settings(ui);
        settings_label(ui,"会话来源");
        settings_card(ui,|ui|{
            ui.add_enabled_ui(self.settings.dabai.agent,|ui|{
                for &(agent,state) in &connections{
                    ui.push_id(agent.name(),|ui|{
                        let key=ui.id().with("connection-panel");
                        let mut details=ui.data(|d|d.get_temp::<bool>(key)).unwrap_or(false);
                        ui.horizontal(|ui|{
                            let toggle=match agent{crate::agent_bridge::Agent::Claude=>&mut self.settings.dabai.claude,crate::agent_bridge::Agent::Codex=>&mut self.settings.dabai.codex,crate::agent_bridge::Agent::Kimi=>&mut self.settings.dabai.kimi,crate::agent_bridge::Agent::WorkBuddy=>&mut self.settings.dabai.workbuddy,crate::agent_bridge::Agent::Doubao=>&mut self.settings.dabai.doubao};
                            ui.label(agent.name());
                            let clicked=ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                                crate::extras::setting_switch(ui,toggle,agent.name());
                                use crate::capsule_desk::Connection;
                                let clicked=ui.add_sized([72.,25.],egui::Button::new("管理连接").selected(details)).clicked();
                                let text=if !*toggle||!self.settings.dabai.agent{"已关闭"}
                                else if self.desk.failed_sources.contains(&agent)||matches!(state,Connection::Partial|Connection::Unreadable){"连接失败"}
                                else if self.desk.hook_sources.contains(&agent)||self.desk.local_sources.contains(&agent){"连接成功"}
                                else if state==Connection::Configured{"等待连接"}else{"未连接"};
                                crate::mcp::status(ui,text).on_hover_text(self.desk.receipt(agent,state));
                                clicked
                            }).inner;
                            if clicked{details=!details;ui.data_mut(|d|d.insert_temp(key,details));}
                        });
                        if details{
                            use crate::capsule_desk::Connection;
                            let action=match state{Connection::Configured=>"断开连接",Connection::Manual|Connection::Unreadable=>"接入说明",Connection::Partial=>"修复连接",_=>"建立连接"};
                            ui.horizontal_wrapped(|ui|{
                                if ui.button(action).clicked(){self.tool_connection_action(agent,state);ui.data_mut(|d|d.remove::<bool>(key));}
                                settings_hint(ui,match state{
                                   Connection::Configured=>"断开会移除会话钩子，本机记录读取由下方开关控制。",
                                   Connection::Manual=>"豆包 · 方舟通过 API 接入会话事件。",
                                   Connection::Unreadable=>"配置无法读取，请先检查原文件。",
                                   _=>"允许小岛接收该客户端的会话状态。"
                                });
                            });
                        }
                    });ui.add_space(4.0);
                }
                if !self.desk.connection_feedback.is_empty(){settings_hint(ui,&self.desk.connection_feedback);}
            });
        });
        settings_label(ui,"会话读取");
        settings_card(ui,|ui|{setting_row(ui,"读取本机会话状态","从 Codex、Claude Code 和 WorkBuddy 的本机记录读取会话状态和助手回复。",&mut self.settings.dabai.local_activity);});
        settings_label(ui,"额度显示");
        settings_card(ui,|ui|{ui.add_enabled_ui(self.settings.dabai.agent,|ui|{
            setting_row(ui,"显示额度摘要","显示已接入来源最近一次可用的额度读数",&mut self.settings.dabai.quota);
            if self.settings.dabai.quota {self.agent_quota_controls(ui);}
        });});
        settings_label(ui,"小岛显示");
        settings_card(ui,|ui|{setting_row(ui,crate::tr!("在灵动胶囊显示进行中的会话","Show active sessions on the capsule"),crate::tr!("任务结束后收起标题。","Hide the title when the task finishes."),&mut self.settings.dabai.show_session_title);});
        settings_label(ui,"会话列表");
        settings_card(ui,|ui|{
            let prefs=&mut self.settings.dabai;
            let mut sort=if prefs.first_seen_sort{2}else if prefs.status_first{0}else{1};
            ui.label("排序");settings_segmented(ui,&mut sort,&[(0,"未读优先"),(1,"最近答复"),(2,"首次出现")],75.0);
            prefs.first_seen_sort=sort==2;prefs.status_first=sort==0;
            ui.label("分组");settings_segmented(ui,&mut prefs.group_sessions,&[(0,"不分组"),(1,"按工具"),(2,"按项目")],75.0);
        });
        settings_label(ui,"弹出提醒");
        settings_card(ui,|ui|{
            let mut on_reply=self.settings.dabai.reply_popup||self.settings.dabai.popup_done;
            let previous=on_reply;
            setting_row(ui,"主对话最终答复时展开","回答完毕后，在岛上展示答复正文。",&mut on_reply);
            if previous!=on_reply {
                self.settings.dabai.reply_popup=on_reply;
                self.settings.dabai.popup_done=false;
            }
            setting_row(ui,"收到授权请求时展开","可在岛上允许或拒绝原工具的请求。",&mut self.settings.dabai.popup_wait);
            setting_row(ui,"会话提示音","",&mut self.settings.dabai.agent_sound);
        });
        settings_label(ui,"在岛上审批");
        settings_card(ui,|ui|{ui.add_enabled_ui(self.settings.dabai.agent,|ui|{
            setting_row(ui,"允许在岛上审批","仅处理 Claude Code 和 Codex 发来的本次请求。",&mut self.settings.dabai.island_approval);
        });});
    }
    pub(crate) fn edge_settings(&mut self,ui:&mut egui::Ui){
        settings_label(ui,crate::tr!("悬停与拖动","Hover and drag"));
        settings_card(ui,|ui|{
            ui.horizontal(|ui|{
                ui.label("悬停展开延迟");
                ui.add(egui::Slider::new(&mut self.settings.dabai.dwell,0.1..=2.0).fixed_decimals(2).suffix(" 秒"));
            });
            settings_hint(ui,crate::tr!("停稳后展开卡片。按住灵动条或胶囊拖动即可移动小岛，松开后保存。","Drag the strip or capsule to move the island. Hover to open the card."));
        });
        self.idle_fold_settings(ui);
        settings_label(ui,"贴边隐藏");
        settings_card(ui,|ui|{
            setting_row(ui,crate::tr!("闲置时贴边","Dock when idle"),crate::tr!("闲置后收至屏幕边缘，显示灵动条。","Show the strip at the screen edge when idle."),&mut self.settings.dabai.auto_edge);
            if self.settings.dabai.auto_edge {
                ui.add_space(5.0);
                ui.horizontal(|ui|{ui.label("闲置时间");ui.add(egui::Slider::new(&mut self.settings.dabai.edge_delay,5..=300).suffix(" 秒"));});
                setting_row(ui,"仅点击唤出","开启后，经过屏幕边缘时继续保持收起",&mut self.settings.dabai.click_only);
                ui.separator();settings_hint(ui,"以下活动期间保持显示");
                for (label,value) in [("AI 会话进行中",&mut self.settings.dabai.keep_agent),("媒体播放中",&mut self.settings.dabai.keep_music),
                    ("专注计时中",&mut self.settings.dabai.keep_timer)]{setting_row(ui,label,"",value);}
            }
        });
    }
    pub(crate) fn expression_gallery(&mut self,ui:&mut egui::Ui){
        settings_label(ui,"Jino的表情");
        settings_card(ui,|ui|{
            let width=ui.available_width().max(1.0);
            let (columns,cell)=expression_columns(width,crate::dabai_face::GALLERY.len());
            let gap=6.0;
            let art_width=(cell-8.0).clamp(1.0,65.0);
            let height=(art_width*40.0/67.0+25.0).max(49.0);
            let preview_id = ui.make_persistent_id("dabai-gallery-preview");
            let preview = ui.data(|data| data.get_temp::<(usize, usize, f64)>(preview_id));
            let now = ui.input(|i| i.time);
            let animate = crate::bar_layout::animations_enabled() && ui.style().animation_time > 0.0;
            for ids in crate::dabai_face::GALLERY.chunks(columns){
                let (space,_)=ui.allocate_exact_size(egui::vec2(width,height),egui::Sense::hover());
                for (col,&i) in ids.iter().enumerate(){
                    let name=&crate::dabai_face::NAMES[i];
                    let chosen=self.dabai.reaction.is_some_and(|(face,until)|face==i&&until>self.t);
                    let min=space.min+egui::vec2(col as f32*(cell+gap),0.0);
                    let rect=egui::Rect::from_min_size(min,egui::vec2(cell,height));
                    let (zh, en) = EXPRESSION_SCENES.get(i).copied().unwrap_or(("点击预览此表情。","Click to preview this expression."));
                    let scene = if crate::locale::is_english() { en } else { zh };
                    let response=ui.interact(rect,ui.make_persistent_id(("expression",i)),egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_ui(|ui| { ui.strong(*name); ui.label(scene); });
                    if chosen || response.hovered() || response.has_focus() {
                        let visuals=ui.style().interact_selectable(&response,chosen);
                        ui.painter().rect_filled(rect,5.,visuals.weak_bg_fill);
                        if response.has_focus(){ui.painter().rect_stroke(rect,5.,ui.visuals().selection.stroke,egui::StrokeKind::Inside);}
                    }
                    let art = egui::Rect::from_center_size(rect.center()-egui::vec2(0.,7.5), egui::vec2(art_width, art_width*40.0/67.0));
                    if ui.is_rect_visible(art) {
                        let entry=preview.filter(|&(_,to,_)| to==i && animate)
                            .map(|(from,_,start)| (from,((now-start)/crate::dabai_face::morph_seconds(i)) as f32))
                            .filter(|&(_,phase)|phase<1.);
                        if entry.is_some(){ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));}
                        let painter=ui.painter().with_clip_rect(art.intersect(ui.clip_rect()));
                        crate::dabai_face::preview(&painter,art,i,entry,response.hover_pos());
                    }
                    ui.painter().text(rect.center_bottom()-egui::vec2(0.,3.),egui::Align2::CENTER_BOTTOM,*name,
                        egui::FontId::new(11.,egui::FontFamily::Name("jino-han".into())),ui.visuals().text_color());
                    response.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,true,*name));
                    if response.clicked() {
                        self.react_face(i);
                        ui.data_mut(|data| data.insert_temp(preview_id, (preview.map_or(0,|(_,to,_)|if to==i {0}else{to}), i, now)));
                        ui.ctx().request_repaint();
                    }
                    if let Some((_, until)) = self.dabai.reaction.filter(|(face, until)| *face == i && *until > self.t) {
                        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(until - self.t));
                    }
                }
            }
        });
    }
    pub(crate) fn toolbar_settings(&mut self,ui:&mut egui::Ui) {
        settings_hint(ui,crate::tr!("拖动左侧手柄可调整灵动卡片顶栏的功能顺序。", "Drag the handles to reorder the card's navigation icons."));
        setting_row(ui,crate::tr!("展开时显示功能图标","Show navigation icons"),crate::tr!("关闭后，可从「更多功能」切换页面。","When off, switch pages using More Features."),&mut self.settings.show_page_shortcuts);
        let tabs=self.toolbar(true);
        let mut reorder=None;let mut jump=None;
        let now=ui.input(|i|i.time);
        let (pos,pressed,released,down,escape)=ui.input(|i|(i.pointer.interact_pos(),i.pointer.primary_pressed(),i.pointer.primary_released(),i.pointer.primary_down(),i.key_pressed(egui::Key::Escape)));
        if escape{self.dabai.drag=None;}
        for (target,tab) in tabs.iter().enumerate() {
            let key=self.tab_key(tab);
            let row=ui.push_id(&key,|ui|ui.horizontal(|ui|{
                let grip=reorder_grip(ui,crate::tr!("按住拖动", "Hold and drag"));
                if pressed && pos.is_some_and(|p|grip.interact_rect.contains(p)){self.dabai.drag=Some((key.clone(),now));}
                let label=self.tab_name(tab).to_owned();
                let (name,bytes)=crate::desk_icons::svg(self.tab_icon(tab));
                ui.add(egui::Image::from_bytes(format!("bytes://dabai/settings-{name}.svg"),bytes).fit_to_exact_size(egui::vec2(16.0,16.0)).tint(self.tab_color(tab)));
                const SETTINGS_BUTTON_WIDTH: f32 = 48.0;
                let name_width=(ui.available_width()-crate::extras::SETTINGS_SWITCH_W-SETTINGS_BUTTON_WIDTH-2.0*ui.spacing().item_spacing.x).max(0.0);
                ui.allocate_ui_with_layout(egui::vec2(name_width,30.0),egui::Layout::left_to_right(egui::Align::Center),|ui|{
                    ui.set_min_width(name_width);
                    ui.add(egui::Label::new(&label).truncate());
                });
                let response=ui.scope(|ui|{
                    ui.spacing_mut().button_padding=egui::vec2(2.0,1.0);
                    ui.add_sized([SETTINGS_BUTTON_WIDTH,32.0], egui::Button::new(egui::RichText::new(crate::tr!("设置","Settings")).size(12.0)).truncate())
                }).inner;
                response.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,ui.is_enabled(),crate::tr!("{}设置","{} settings";label)));
                if response.clicked(){jump=Some(tab.clone());}
                let title=crate::tr!("启用{}", "Enable {}";label);
                match tab{
                    Tab::Home=>{crate::extras::setting_switch(ui,&mut self.settings.dabai.home_enabled,&title);}
                    Tab::Controls=>{crate::extras::setting_switch(ui,&mut self.settings.dabai.controls_enabled,&title);}
                    Tab::Agent=>{crate::extras::setting_switch(ui,&mut self.settings.dabai.agent,&title);}
                    Tab::Messages=>{crate::extras::setting_switch(ui,&mut self.settings.notifications,&title);}
                    Tab::Clipboard=>{
                        if crate::extras::setting_switch(ui,&mut self.settings.clipboard_history,&title) && self.settings.clipboard_history && !self.module_on(crate::app::SHELF_PAGE){
                            self.set_page_visible(crate::app::SHELF_PAGE,true);
                        }
                    }
                    Tab::Page(i) if *i<self.settings.page_order.len()=>self.module_setting_switch(ui,*i,&title),
                    Tab::Page(_)=>unreachable!("toolbar contains only built-in pages"),
                }
            })).inner.response;
            if self.dabai.drag.as_ref().is_some_and(|(_,at)|now-at>=0.18)
                && pos.is_some_and(|p|ui.clip_rect().contains(p)&&row.rect.contains(p)){
                let accent=crate::settings_theme::accent(ui.ctx());
                ui.painter().hline(row.rect.x_range(),row.rect.center().y+if pos.unwrap().y<row.rect.center().y{-15.0}else{15.0},egui::Stroke::new(2.0,accent));
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                if released {reorder=Some(target);}
            }
        }
        if self.dabai.drag.is_some()&&down {
            scroll_dragged_rows(ui,pos);
        }
        if released||!down {
            if let (Some(to),Some((key,_)))=(reorder,self.dabai.drag.take()){
                if let Some(from)=tabs.iter().position(|tab|self.tab_key(tab)==key){self.move_toolbar(tabs,from,to);}
            }
        }
        if let Some(tab)=jump{match tab{Tab::Home=>self.open_home_shortcut_settings(),Tab::Controls=>{self.settings_open=false;self.choose_tab(&tab);self.open=true;self.forced_open_until=self.t+6.0;},Tab::Agent=>self.settings_tab=19,Tab::Messages=>self.settings_tab=6,Tab::Clipboard=>self.settings_tab=4,Tab::Page(i)=>self.open_feature_settings(i)}}
    }
    pub(crate) fn move_toolbar(&mut self,mut tabs:Vec<Tab>,from:usize,to:usize){
        if from==to||from>=tabs.len()||to>=tabs.len(){return;}
        let tab=tabs.remove(from);tabs.insert(to,tab);
        let order:Vec<_>=tabs.iter().map(|t|self.tab_key(t)).collect();
        let mut retained:Vec<_>=self.settings.dabai.toolbar.iter().filter(|k|!order.contains(k)).cloned().collect();
        self.settings.dabai.toolbar=order;self.settings.dabai.toolbar.append(&mut retained);
        // The mail page shares the Messages tab and has no draggable row.
        // Keep its existing place when committing the reordered visible builtins.
        let old=self.settings.page_order;
        let mut builtin=tabs.iter().filter_map(|t|if let Tab::Page(i)=t{(*i<old.len()).then_some(*i)}else{None});
        for (target,previous) in self.settings.page_order.iter_mut().zip(old){
            if previous!=5 {if let Some(page)=builtin.next(){*target=page;}}
        }
    }
}

pub(crate) fn reorder_grip(ui: &mut egui::Ui, hint: &str) -> egui::Response {
    reorder_grip_with_id(ui, ui.make_persistent_id("reorder-grip"), hint)
}

pub(crate) fn reorder_grip_with_id(ui: &mut egui::Ui, id: egui::Id, hint: &str) -> egui::Response {
    let (_, rect) = ui.allocate_space(egui::vec2(24.0, 34.0));
    let grip = ui.interact(rect, id, egui::Sense::click_and_drag());
    let color = ui.visuals().weak_text_color();
    for x in [-2.2, 2.2] {
        for y in [-4.2, 0.0, 4.2] {
            ui.painter().circle_filled(rect.center() + egui::vec2(x, y), 1.25, color);
        }
    }
    grip.on_hover_text(hint).on_hover_cursor(egui::CursorIcon::Grab)
}

pub(crate) fn reorder_keyboard_destination(
    ui: &egui::Ui, grip: &egui::Response, index: usize, count: usize, refocus: Option<egui::Id>,
) -> Option<usize> {
    if grip.clicked() { grip.request_focus(); }
    if !grip.has_focus() { return None; }
    if grip.gained_focus() || refocus == Some(grip.id) { grip.scroll_to_me(None); }
    let stroke = egui::Stroke::new(1.5, crate::settings_theme::accent(ui.ctx()));
    ui.painter().rect_stroke(grip.rect.shrink(1.0), 4.0, stroke, egui::StrokeKind::Inside);
    ui.input_mut(|i| {
        if i.pointer.primary_down() { return None; }
        if i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowUp) {
            Some(index.saturating_sub(1))
        } else if i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowDown) {
            Some((index + 1).min(count - 1))
        } else {
            None
        }
    })
}

pub(crate) fn scroll_dragged_rows(ui: &egui::Ui, pointer: Option<egui::Pos2>) {
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(35));
    let clip = ui.clip_rect();
    if let Some(pos) = pointer.filter(|p| clip.x_range().contains(p.x)) {
        if pos.y < clip.top() + 24.0 {
            ui.scroll_with_delta(egui::vec2(0.0, 9.0));
        } else if pos.y > clip.bottom() - 24.0 {
            ui.scroll_with_delta(egui::vec2(0.0, -9.0));
        }
    }
}

fn expression_columns(width:f32,count:usize)->(usize,f32){
    const GAP:f32=6.0;
    const MIN_CELL:f32=66.0;
    let columns=(((width+GAP)/(MIN_CELL+GAP)).floor() as usize).clamp(1,count.max(1));
    (columns,((width-GAP*(columns-1) as f32)/columns as f32).max(1.0))
}

#[test]
fn v3_expression_grid_fills_each_available_width(){
    for (width,expected) in [(36.,1),(230.,3),(450.,6),(640.,8),(918.,12)]{
        let (cols,cell)=expression_columns(width,30);
        assert_eq!(cols,expected);
        assert!((cell*cols as f32+6.*(cols-1) as f32-width).abs()<0.01);
    }
}
