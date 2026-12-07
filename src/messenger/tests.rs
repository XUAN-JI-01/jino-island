use super::*;
    #[test]
    fn qq_logo_has_no_pale_fringe_around_the_black_head(){
        let image=image::load_from_memory(include_bytes!("../../assets/qq-client.png")).unwrap().into_rgba8();
        for y in image.height()/5..image.height()/3{
            let edge=(0..image.width()/2).find_map(|x|{let pixel=image.get_pixel(x,y);(pixel[3]>=128).then_some(pixel)}).unwrap();
            assert!(edge[0]<32 && edge[1]<32 && edge[2]<32,"QQ 黑色头部的外缘不能带浅色描边：{edge:?}");
        }
    }
    #[test]
    fn registered_adapters_have_distinct_identities_and_matching_backends(){
        for client in Messenger::ALL{
            let adapter=client.adapter();assert_eq!(adapter.client,client);
            assert_eq!(Messenger::from_notification_id(adapter.notification_id),Some(client));
            assert!(!adapter.process_names.is_empty());
            #[cfg(windows)]{
                assert_eq!(adapter.native.taskbar.is_some(),adapter.capture==Capture::Taskbar);
            }
        }
        assert_eq!(Messenger::from_notification_id(" qq "),Some(Messenger::Qq));
        assert_eq!(Messenger::from_notification_id("Tencent.Weixin"),Some(Messenger::Wechat));
        for id in ["QQMusic","企业微信助手","FeishuMeeting","DingTalkHelper","unknown"]{assert_eq!(Messenger::from_notification_id(id),None,"未接入的应用不能误认为现有客户端");}
    }
    #[test]
    fn taskbar_clients_do_not_duplicate_system_toasts_or_hide_other_apps(){
        assert_eq!(taskbar_client("微信","unknown"),Some(Messenger::Wechat));
        assert_eq!(taskbar_client("unknown","Tencent.WeChat"),Some(Messenger::Wechat));
        assert_eq!(taskbar_client("企业微信","WeCom"),Some(Messenger::WeCom));
        assert_eq!(taskbar_client("飞书","com.electron.Feishu"),Some(Messenger::Feishu));
        assert_eq!(taskbar_client("微信","com.electron.Feishu"),Some(Messenger::Feishu));
        assert_eq!(taskbar_client("微信","QQ"),None,"可信应用标识优先于显示名称");
        assert!(NotificationFilter::Only(Messenger::Qq).allows("qq"));
        assert!(!NotificationFilter::Only(Messenger::Qq).allows("WeChat"));
        assert!(NotificationFilter::All.allows("DingTalk"));
    }
    #[test]
    fn viewing_a_client_never_acknowledges_another_client_or_unknown_toast_account(){
        let wx=Unread{source:Messenger::Wechat,pid:100,window:11};
        let qq=Unread{source:Messenger::Qq,pid:100,window:11};
        assert!(!wx.viewed_by(Messenger::Qq,100));assert!(!qq.viewed_by(Messenger::Qq,200));
        assert!(qq.viewed_by(Messenger::Qq,100));
        assert!(!Unread::of(Messenger::Qq).viewed_by(Messenger::Qq,100));
        assert!(Unread::of(Messenger::Wechat).viewed_by(Messenger::Wechat,100));
    }
    #[test]
    fn account_history_rejects_foreign_client_samples_and_keeps_notification_namespaces_separate(){
        let target=|source|Target{unread:Unread{source,pid:100,window:11},started:1};
        let mut wx=AccountHistory::new(Messenger::Wechat);let mut qq=AccountHistory::new(Messenger::Qq);
        for at in [10,20]{wx.observe(at,Some(vec![target(Messenger::Wechat)]));qq.observe(at,Some(vec![target(Messenger::Qq)]));}
        assert_eq!(wx.target(1,15,|_|true),Some(target(Messenger::Wechat)));
        assert_eq!(qq.target(1,15,|_|true),Some(target(Messenger::Qq)));
        qq.observe(30,Some(vec![target(Messenger::Wechat)]));
        assert_eq!(qq.target(2,25,|_|true),None);
        assert_eq!(qq.target(1,15,|_|true),None);
        assert_eq!(wx.target(1,15,|_|true),Some(target(Messenger::Wechat)));
    }
    #[test]
    fn single_account_notifications_can_arrive_after_the_next_account_sample(){
        let a=Target{unread:Unread{source:Messenger::Qq,pid:100,window:11},started:1};
        let b=Target{unread:Unread{pid:200,window:22,..a.unread},started:2};
        let mut history=AccountHistory::new(Messenger::Qq);
        for at in [10_000_000,20_000_000,30_000_000]{history.observe(at,Some(vec![a]));}
        assert_eq!(history.target(1,15_000_000,|_|true),Some(a),"连续单账号期间的延迟通知也应能绑定");
        history.observe(40_000_000,Some(vec![a,b]));
        history.observe(50_000_000,Some(vec![b]));history.observe(60_000_000,Some(vec![b]));
        assert_eq!(history.target(2,35_000_000,|_|true),None,"单账号区间重置后，旧通知不能绑定剩余账号");
        assert_eq!(history.target(3,45_000_000,|_|true),None,"从多账号变成单账号的交界期间仍不能猜测");
        assert_eq!(history.target(4,55_000_000,|_|true),Some(b));
    }
    #[test]
    fn single_account_intervals_restart_after_missing_samples_or_long_pauses(){
        let a=Target{unread:Unread{source:Messenger::Qq,pid:100,window:11},started:1};
        for interrupted in [None,Some(Vec::new()),Some(vec![Target{started:2,..a}])]{
            let mut history=AccountHistory::new(Messenger::Qq);
            for at in [10_000_000,20_000_000,30_000_000]{history.observe(at,Some(vec![a]));}
            history.observe(40_000_000,interrupted);
            history.observe(50_000_000,Some(vec![a]));history.observe(60_000_000,Some(vec![a]));
            assert_eq!(history.target(1,35_000_000,|_|true),None,"中断之前的通知不能借用恢复后的单账号区间");
            assert_eq!(history.target(2,55_000_000,|_|true),Some(a));
            history.observe(100_000_000,Some(vec![a]));history.observe(110_000_000,Some(vec![a]));
            assert_eq!(history.target(3,85_000_000,|_|true),None,"长时间暂停期间也不能猜账号");
            assert_eq!(history.target(4,105_000_000,|_|true),Some(a));
        }
    }
    #[test]
    fn errors_use_state_instead_of_translated_error_text(){
        assert_eq!(OpenError::Exited.message(Messenger::Qq),"QQ 账号已退出");
        assert_eq!(OpenError::Exited.message(Messenger::Wechat),"微信 账号已退出");
        assert_ne!(OpenError::Failed("账号已退出".into()),OpenError::Exited);
        assert!(!OpenError::Unavailable.message(Messenger::Qq).contains("已退出"));
    }

#[test]
fn notification_source_mask_checks_fallback_identity_and_unknown_apps() {
    let wechat=crate::message_source::Source::Client(Messenger::Wechat).bit();
    let qq=crate::message_source::Source::Client(Messenger::Qq).bit();
    assert!(NotificationFilter::Selected.includes("微信","test.desktop.window",wechat));
    assert!(!NotificationFilter::Selected.includes("微信","test.desktop.window",qq));
    assert!(!NotificationFilter::All.includes("微信","QQ",wechat));
    assert!(NotificationFilter::Only(Messenger::Qq).includes("任意","QQ",qq));
    assert!(!NotificationFilter::Only(Messenger::Qq).includes("任意","QQ",0));
    assert!(!NotificationFilter::Only(Messenger::Qq).includes("QQ","QQMusic",qq));
    assert!(!NotificationFilter::Selected.includes("其他","other",u16::MAX));
    assert!(NotificationFilter::All.includes("其他","other",0));
    assert!(!NotificationFilter::All.includes("邮箱","test.mail",0));
    assert!(NotificationFilter::Selected.includes("邮箱","test.mail",crate::message_source::Source::Mail.bit()));
}
