use super::{Failure, Provider};
use crate::mail::Meeting;

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct ReadReport {
    pub calendars: usize,
    pub received: usize,
    pub failed: usize,
    pub invalid: usize,
    pub outside: usize,
    pub cancelled: usize,
    pub unsupported: usize,
    pub limited: bool,
    pub issue: Option<String>,
    pub status: Option<u16>,
}
impl ReadReport {
    pub(super) fn problem(&mut self, reason: impl Into<String>) {
        self.issue.get_or_insert_with(|| reason.into());
    }
    pub(super) fn failure(&mut self, error: &Failure) {
        self.failed += 1;
        self.status = self.status.or(error.status);
        self.issue.get_or_insert_with(|| error.message.clone());
    }
    pub(crate) fn merge(&mut self, part: ReadReport) {
        macro_rules! add {($($n:ident),+)=>{ $(self.$n=self.$n.saturating_add(part.$n);)+ };}
        add!(
            calendars,
            cancelled,
            received,
            outside,
            invalid,
            failed,
            unsupported
        );
        self.limited |= part.limited;
        self.status = self.status.or(part.status);
        if self.issue.is_none() {
            self.issue = part.issue;
        }
    }
    pub fn warning(&self) -> String {
        let mut notices = Vec::new();
        if self.failed != 0 {
            notices.push(
                crate::tr!("{} 处日历读取失败","Calendars that could not be read: {}";self.failed),
            );
        }
        if self.invalid != 0 {
            notices.push(crate::tr!("{} 条日程无法解析","Unreadable events: {}";self.invalid));
        }
        if self.unsupported != 0 {
            notices.push(crate::tr!("{} 条待办等非日程记录已跳过","Skipped non-event items: {}";self.unsupported));
        }
        if self.limited {
            notices.push(
                crate::tr!(
                    "已达到读取上限，结果可能不完整",
                    "Calendar read limit reached. Some entries may be missing."
                )
                .to_string(),
            );
        }
        if !notices.is_empty() {
            notices.extend(self.issue.iter().cloned());
        }
        notices.join("；")
    }
}
pub struct Fetched {
    pub events: Vec<Meeting>,
    pub href: String,
    pub report: ReadReport,
}
impl Fetched {
    pub(super) fn has_parse_errors_without_events(&self) -> bool {
        self.report.invalid != 0 && self.events.is_empty()
    }
}
pub struct ParsedEvents {
    pub report: ReadReport,
    pub events: Vec<Meeting>,
}
pub(super) fn record_fetch(provider: Provider, scope: &str, result: &Result<Fetched, Failure>) {
    if cfg!(test) {
        return;
    }
    let none = ReadReport::default();
    let (report, count, code, reason) = match result {
        Ok(read) => (&read.report, read.events.len(), read.report.status, "none"),
        Err(error) => {
            let summary = error.report.as_ref().unwrap_or(&none);
            (summary, 0, error.status.or(summary.status), error.kind)
        }
    };
    let now = chrono::Utc::now().timestamp();
    let provider = provider.key();
    let metrics=format!("{now} provider={provider} scope={scope} error={} reason={reason} calendars={} failed={} received={} parsed_instances={count} outside={} invalid={} unsupported={} cancelled={} limited={} status={}",result.is_err(),report.calendars,report.failed,report.received,report.outside,report.invalid,report.unsupported,report.cancelled,report.limited,code.unwrap_or_default());
    crate::resources::append_log(
        &crate::model::config_dir().join("diagnostics"),
        "calendar.log",
        &metrics,
    );
}
