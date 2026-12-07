use crate::{
    app::App,
    calendar::{self, ReadReport},
    local_calendar::{self, Entry},
    mail::Meeting,
};
use chrono::{Duration, Utc};
use std::collections::HashSet;
const LIMIT: usize = 5000;
/// Reproduce the fingerprint of an occurrence without a calendar UID across versions.
fn missing_uid(event: &Meeting) -> String {
    let start = event.start.to_string();
    let parts = ["t", &start, "|", event.title.trim()];
    let mut value = 1_469_598_103_934_665_603u64;
    for part in parts {
        for byte in part.bytes() {
            value ^= u64::from(byte);
            value = value.wrapping_mul(1_099_511_628_211);
        }
    }
    format!("ics-missing-{value:016x}-{start}")
}
#[derive(Default)]
struct Summary {
    parsed: ReadReport,
    added: usize,
    duplicates: usize,
    overflow: usize,
    errors: Vec<String>,
}
impl Summary {
    fn message(&self) -> String {
        let mut lines = vec![if self.added == 0 {
            crate::tr!("没有新增日程", "No new events").into()
        } else {
            crate::tr!("已导入 {} 个日程","Events imported: {}";self.added)
        }];
        if self.duplicates > 0 {
            lines.push(crate::tr!("{} 个已存在已跳过","Duplicates skipped: {}";self.duplicates));
        }
        if self.overflow > 0 {
            lines.push(crate::tr!("已达到 5000 个本机日程上限，{} 个未导入","Reached the 5,000 local event limit. Skipped: {}";self.overflow));
        }
        if self.parsed.outside > 0 {
            lines.push(crate::tr!("{} 个超出导入范围（过去 30 天至未来一年）","Outside the import window (past 30 days to next year): {}";self.parsed.outside));
        }
        if self.parsed.cancelled > 0 {
            lines.push(crate::tr!("{} 个已取消日程未导入","Canceled events skipped: {}";self.parsed.cancelled));
        }
        let warning = self.parsed.warning();
        if !warning.is_empty() {
            lines.push(warning);
        }
        lines.extend(self.errors.iter().cloned());
        lines.join(crate::tr!("；", ". "))
    }
    #[cfg(not(test))]
    fn log(&self, files: usize) {
        let r = &self.parsed;
        let record=format!("{} source=ics files={files} received={} imported={} duplicates={} capacity={} outside={} invalid={} unsupported={} file_errors={} limited={}",
            Utc::now().timestamp(),r.received,self.added,self.duplicates,self.overflow,r.outside,r.invalid,r.unsupported,self.errors.len(),r.limited);
        crate::resources::append_log(
            &crate::model::config_dir().join("diagnostics"),
            "calendar.log",
            &record,
        );
    }
}

impl App {
    pub fn import_ics(&mut self, files: &[(String, String)]) -> String {
        if !self.calendar.local_error.is_empty() {
            return self.calendar.local_error.clone();
        }
        let entries = &mut self.calendar.local;
        let original_len = entries.len();
        let mut known = HashSet::with_capacity(original_len);
        for entry in entries.iter() {
            let event = &entry.event;
            known.insert(event.uid.clone());
            if event.uid == format!("ics--{}", event.start) {
                known.insert(missing_uid(event));
            }
        }
        let mut result = Summary::default();
        let now = Utc::now();
        for (name, contents) in files {
            let parsed = match calendar::inspect_ics(
                contents,
                now - Duration::days(30),
                now + Duration::days(366),
            ) {
                Ok(list) => list,
                Err(problem) => {
                    result
                        .errors
                        .push(crate::tr!("{name}：{problem}","{name}: {problem}";));
                    continue;
                }
            };
            result.parsed.merge(parsed.report);
            for mut event in parsed.events {
                let uid = if event.uid.is_empty() {
                    missing_uid(&event)
                } else {
                    format!("ics-{}-{}", event.uid, event.start)
                };
                if known.contains(&uid) {
                    result.duplicates += 1;
                    continue;
                }
                if entries.len() >= LIMIT {
                    result.overflow += 1;
                    continue;
                }
                known.insert(uid.clone());
                event.uid = uid;
                if !event.end.is_some_and(|end| end > event.start) {
                    event.end =
                        Some(
                            event
                                .start
                                .saturating_add(if event.all_day { 86400 } else { 3600 }),
                        );
                }
                let reminder = if event.all_day { None } else { Some(15) };
                entries.push(Entry { event, reminder });
                result.added += 1;
            }
        }
        if result.added > 0 {
            if let Err(problem) = local_calendar::save(entries) {
                entries.truncate(original_len);
                return problem;
            }
        }
        #[cfg(not(test))]
        result.log(files.len());
        self.calendar.import_note = result.message();
        self.calendar.import_note.clone()
    }
}
