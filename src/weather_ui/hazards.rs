//! Only active provider-issued alerts may enter the reminder queue.
use super::*;
use crate::{
    extras::{setting_row, settings_card, settings_hint},
    qweather::{self, Error, Provider},
};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    sync::mpsc::{Receiver, TryRecvError},
};

#[derive(Default)]
pub(crate) struct State {
    source: Option<(String, String, qweather::Location)>,
    next: i64,
    pending: Option<Receiver<Result<Value, Error>>>,
    error: Option<Error>,
    seen: BTreeMap<String, (u8, i64)>,
    current: Vec<(String, String)>,
}
pub(crate) fn face(body: &str) -> usize {
    let label = body.lines().next().unwrap_or_default();
    for (terms, id) in [
        ("冰雹", 88),
        ("沙尘|扬沙|浮尘", 90),
        ("雷|闪电", 82),
        ("暴雨|强降水|洪水", 81),
        ("暴雪|雪", 83),
        ("寒潮|低温|霜冻|结冰", 87),
        ("雾|霾", 84),
        ("大风|台风|龙卷", 85),
        ("高温|热浪", 86),
        ("降雨|雨", 80),
    ] {
        if terms.split('|').any(|v| label.contains(v)) {
            return id;
        }
    }
    8
}
pub(crate) fn color(name: &str) -> Color32 {
    if name.contains("红色") {
        Color32::from_rgb(255, 99, 97)
    } else if name.contains("橙色") {
        Color32::from_rgb(255, 155, 58)
    } else if name.contains("蓝色") {
        Color32::from_rgb(87, 182, 255)
    } else {
        Color32::from_rgb(255, 210, 69)
    }
}
fn timestamp(s: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(s)
        .or_else(|_| chrono::DateTime::parse_from_str(s, "%Y-%m-%dT%H:%M%:z"))
        .ok()
        .map(|d| d.timestamp())
}
fn short(v: &Value) -> String {
    v.as_str()
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control())
        .take(112)
        .collect()
}
impl State {
    fn ingest(&mut self, data: &Value, now: i64) -> Result<Vec<String>, Error> {
        let mut out = vec![];
        let mut active = vec![];
        let empty = vec![];
        let alerts = data["alerts"]
            .as_array()
            .or_else(|| (data["metadata"]["zeroResult"] == true).then_some(&empty))
            .ok_or(Error::Response)?;
        let credits = data["metadata"]["attributions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str())
            .take(8)
            .collect::<Vec<_>>()
            .join("\n");
        self.seen.retain(|_, (_, until)| *until > now);
        let replaced = alerts
            .iter()
            .filter(|v| matches!(v["messageType"]["code"].as_str(), Some("cancel" | "update")))
            .flat_map(|v| {
                v["messageType"]["supersedes"]
                    .as_array()
                    .into_iter()
                    .flatten()
            })
            .filter_map(Value::as_str)
            .collect::<std::collections::HashSet<_>>();
        for v in alerts.iter().take(64) {
            let id = short(&v["id"]);
            if id.is_empty()
                || replaced.contains(id.as_str())
                || !matches!(v["messageType"]["code"].as_str(), Some("alert" | "update"))
            {
                continue;
            }
            let until = match v["expireTime"].as_str() {
                Some(t) => match timestamp(t) {
                    Some(u) if u > now => u,
                    _ => continue,
                },
                None => now + 86400,
            };
            if v["effectiveTime"]
                .as_str()
                .and_then(timestamp)
                .is_some_and(|t| t > now)
            {
                continue;
            }
            let (rank, level) = match v["color"]["code"].as_str() {
                Some("red") => (4, "红色"),
                Some("orange") => (3, "橙色"),
                Some("yellow") => (2, "黄色"),
                Some("blue") => (1, "蓝色"),
                _ => match v["severity"].as_str() {
                    Some("extreme") => (4, "极端"),
                    Some("severe") => (3, "严重"),
                    Some("moderate") => (2, "中度"),
                    _ => (1, ""),
                },
            };
            let old = std::iter::once(id.as_str())
                .chain(
                    v["messageType"]["supersedes"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str),
                )
                .filter_map(|k| self.seen.get(k))
                .map(|x| x.0)
                .max()
                .unwrap_or(0);
            let kind = short(&v["eventType"]["name"]);
            let headline = short(&v["headline"]);
            if kind.is_empty() && headline.is_empty() {
                continue;
            }
            let label = if kind.is_empty() {
                headline.clone()
            } else {
                format!("{kind}{level}预警")
            };
            let description = v["description"]
                .as_str()
                .unwrap_or("")
                .chars()
                .take(680)
                .collect::<String>();
            let body = format!(
                "{label}\n{headline}\n{}\n{description}\n和风天气\n{credits}",
                short(&v["senderName"])
            );
            self.seen.insert(id.clone(), (rank, until + 86400));
            active.push((id, body.clone()));
            if rank > old {
                out.push((rank, body));
            }
        }
        self.current = active;
        out.sort_by_key(|v| std::cmp::Reverse(v.0));
        Ok(out.into_iter().map(|(_, b)| b).collect())
    }
}
impl App {
    pub fn warning_settings(&mut self, ui: &mut egui::Ui) {
        let active = self.weather_source.selected == Provider::Qweather
            && self.uses_qweather()
            && self.weather_source.client.is_some()
            && self.weather_source.config.location.is_some();
        settings_card(ui, |ui| {
            let mut on = active && self.settings.dabai.atmosphere.warnings;
            ui.add_enabled_ui(active, |ui| {
                if setting_row(
                    ui,
                    crate::tr!("天气预警播报","Weather alerts"),
                    if active {crate::tr!("收到和风天气预警时，在岛上展示预警等级和 Jino 表情。","Show the alert level and Jino on the island.")}
                    else {crate::tr!("仅和风天气支持。测试连接并选择城市后可开启。","Requires QWeather. Test the connection and choose a city first.")},
                    &mut on,
                ) {
                    self.settings.dabai.atmosphere.warnings = on;
                    self.atmosphere.warning = State::default();
                    self.alerts.retain(|a| a.title != "天气预警");
                    self.notice.take_if(|a| a.title == "天气预警");
                }
            });
            if on {
                settings_hint(ui,"每 15 分钟查询一次，计入和风请求额度。预警可能延迟，请以当地气象部门发布为准。");
                let s = &mut self.atmosphere.warning;
                if let Some(err) = s.error {
                    settings_hint(ui, err.text());
                    if ui.button("重新检查预警").clicked() {
                        s.next = 0;
                        s.error = None;
                    }
                } else if s.next != 0 && s.pending.is_none() && s.current.is_empty() {
                    settings_hint(ui, "上次查询没有生效中的预警");
                }
                for (id, body) in &s.current {
                    egui::CollapsingHeader::new(body.lines().next().unwrap_or("天气预警"))
                        .id_salt(id)
                        .show(ui, |ui| {
                            ui.label(body);
                        });
                }
            }
        });
    }
    pub(crate) fn warning_tick(&mut self, env: &Env) {
        let active = self.module_on(WEATHER_PAGE)
            && self.settings.dabai.atmosphere.warnings
            && self.settings.notifications
            && self.uses_qweather();
        let cfg = &self.weather_source.config;
        let Some((client, place)) = self
            .weather_source
            .client
            .as_ref()
            .zip(cfg.location.as_ref())
            .filter(|_| active)
        else {
            if self.atmosphere.warning.source.is_some() {
                self.atmosphere.warning = State::default();
                self.alerts.retain(|a| a.title != "天气预警");
                self.notice.take_if(|a| a.title == "天气预警");
            }
            return;
        };
        let s = &mut self.atmosphere.warning;
        if s.source.as_ref().is_none_or(|(host, slot, loc)| {
            host != &cfg.host || slot != &cfg.credential || loc != place
        }) {
            *s = State {
                source: Some((cfg.host.clone(), cfg.credential.clone(), place.clone())),
                ..Default::default()
            };
            self.alerts.retain(|a| a.title != "天气预警");
            self.notice.take_if(|a| a.title == "天气预警");
        }
        if env.screen_locked || env.recording {
            return;
        }
        let now = chrono::Utc::now().timestamp();
        if let Some(rx) = s.pending.as_ref() {
            let result = match rx.try_recv() {
                Ok(v) => v,
                Err(TryRecvError::Empty) => return,
                Err(_) => Err(Error::Network),
            };
            s.pending = None;
            match result.and_then(|v| s.ingest(&v, now)) {
                Ok(list) => {
                    s.error = None;
                    let valid = |a: &crate::extras::Alert| {
                        a.title != "天气预警" || s.current.iter().any(|(_, body)| body == &a.body)
                    };
                    self.alerts.retain(valid);
                    self.notice.take_if(|a| !valid(a));
                    for body in list.into_iter().take(4) {
                        self.alert("天气预警", body, WEATHER_PAGE, false);
                    }
                }
                Err(err) => {
                    s.error = Some(err);
                    if matches!(
                        err,
                        Error::Rate | Error::Auth | Error::Storage
                    ) {
                        s.next = i64::MAX;
                    } else if err == Error::Limit {
                        s.next = now + 60;
                    }
                }
            }
            return;
        }
        if now >= s.next {
            if s.error == Some(Error::Limit) && qweather::budget_exhausted() {
                s.next = now + 60;
                return;
            }
            let client = client.clone();
            let place = place.clone();
            s.next = now + 900;
            s.pending = Some(qweather::spawn(move || client.warnings(&place)));
        }
    }
}

#[test]
fn island_122_official_warnings() {
    let mut s = State::default();
    let mut data = serde_json::json!({"alerts":[{"id":"a","messageType":{"code":"alert"},"eventType":{"name":"大风"},"color":{"code":"blue"},"expireTime":"2026-12-16T08:30+08:00"}]});
    let now = timestamp("2026-12-15T05:00+08:00").unwrap();
    assert_eq!(s.ingest(&data, now).unwrap().len(), 1);
    assert!(s.ingest(&data, now).unwrap().is_empty());
    data["alerts"][0]["id"] = "b".into();
    data["alerts"][0]["messageType"] = serde_json::json!({"code":"update","supersedes":["a"]});
    assert!(s.ingest(&data, now).unwrap().is_empty());
    data["alerts"][0]["color"]["code"] = "red".into();
    assert_eq!(s.ingest(&data, now).unwrap().len(), 1);
    data["alerts"][0]["messageType"]["code"] = "cancel".into();
    assert!(s.ingest(&data, now).unwrap().is_empty() && s.current.is_empty());
    data["alerts"][0]["messageType"]["code"] = "alert".into();
    assert!(s.ingest(&data, now + 86400 * 2).unwrap().is_empty() && s.current.is_empty());
    assert_eq!(face("大风蓝色预警"), 85);
    assert_eq!(face("高温红色预警"), 86);
    assert_eq!(face("寒潮黄色预警"), 87);
    assert_eq!(face("雷暴预警"), 82);
}
