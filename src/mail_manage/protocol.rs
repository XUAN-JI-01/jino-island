//! RFC 9051 UID operations and RFC 6154 special-use discovery. Never expunge
//! an entire mailbox as a fallback for an unsupported UID MOVE.
use super::{Action, Folder, Request, Snapshot};
use imap::{
    types::{Fetch, Flag, Mailbox, NameAttribute},
    Session,
};
use std::{
    collections::{BTreeSet, HashSet},
    fmt::Write as _,
    io::{Read, Write},
    sync::OnceLock,
};
fn failure(at: &str, e: imap::Error) -> String {
    let detail = match e {
        imap::Error::No(_) => "服务器拒绝操作",
        imap::Error::Bad(_) => "服务器不支持该操作",
        _ => "连接中断，请刷新后确认结果",
    };
    format!("{at}：{detail}")
}
fn uid_list(ids: &[u32]) -> String {
    let mut result = String::new();
    for n in ids {
        if !result.is_empty() {
            result.push(',')
        }
        let _ = write!(result, "{n}");
    }
    result
}
fn mailboxes() -> &'static [String] {
    use base64::Engine;
    static NAMES: OnceLock<Vec<String>> = OnceLock::new();
    NAMES.get_or_init(|| {
        let mut names = [
            "Deleted Items",
            "[Gmail]/Trash",
            "Deleted Messages",
            "INBOX/Trash",
            "INBOX.Trash",
            "Trash",
        ]
        .map(str::to_owned)
        .to_vec();
        for literal in ["废纸篓", "废件箱", "垃圾箱", "已删除", "已删除邮件"] {
            names.push(literal.into());
            let bytes: Vec<_> = literal.encode_utf16().flat_map(u16::to_be_bytes).collect();
            let b64 = base64::engine::general_purpose::STANDARD_NO_PAD.encode(bytes);
            names.push(format!("&{}-", b64.replace('/', ",")));
        }
        names
    })
}
fn trash<S: Read + Write>(client: &mut Session<S>) -> Result<String, String> {
    let list = client
        .list(Some(""), Some("*"))
        .map_err(|e| failure("读取回收站", e))?;
    let mut alias = None;
    for mailbox in list.iter() {
        let flags = mailbox.attributes();
        if flags.contains(&NameAttribute::NoSelect) {
            continue;
        }
        if flags.iter().any(
            |a| matches!(a,NameAttribute::Custom(name) if name.eq_ignore_ascii_case("\\Trash")),
        ) {
            return Ok(mailbox.name().into());
        }
        if alias.is_none()
            && mailboxes()
                .iter()
                .any(|name| mailbox.name().eq_ignore_ascii_case(name))
        {
            alias = Some(mailbox.name().to_owned());
        }
    }
    alias.ok_or_else(|| "未识别到邮箱回收站，请先在邮箱客户端确认回收站文件夹".into())
}
fn selected(state: imap::Result<Mailbox>) -> Result<(u32, u32), String> {
    let view = state.map_err(|e| failure("打开邮件文件夹", e))?;
    let id = view
        .uid_validity
        .filter(|v| *v != 0)
        .ok_or("邮箱未提供稳定的邮件标识，暂不能整理")?;
    Ok((id, view.exists))
}
fn select<S: Read + Write>(
    s: &mut Session<S>,
    name: &str,
    expected: Option<u32>,
    write: bool,
) -> Result<(u32, u32), String> {
    let state = if write {
        s.select(name)
    } else {
        s.examine(name)
    };
    let (stamp, count) = selected(state)?;
    if write && Some(stamp) != expected {
        return Err("邮件列表已变化，请刷新后重试".into());
    }
    Ok((stamp, count))
}
fn change<S: Read + Write>(
    s: &mut Session<S>,
    r: &Request,
    dest: Option<&str>,
) -> Result<(), String> {
    let uid = match r.action {
        Action::Load => return Ok(()),
        Action::ReadAll => {
            let unread = s
                .uid_search("UNSEEN UNDELETED")
                .map_err(|e| failure("读取未读邮件", e))?;
            let mut ordered: Vec<_> = unread.into_iter().filter(|x| *x > 0).collect();
            ordered.sort_unstable();
            for group in ordered.chunks(200) {
                s.uid_store(uid_list(group), "+FLAGS.SILENT (\\Seen)")
                    .map_err(|e| failure("全部标为已读", e))?;
            }
            return Ok(());
        }
        Action::Read { uid, .. } | Action::Move { uid } => uid,
    };
    if uid == 0 {
        return Err("邮件标识无效，请刷新".into());
    }
    let exists = s
        .uid_search(format!("UID {uid}"))
        .map_err(|e| failure("确认邮件", e))?;
    if !exists.contains(&uid) {
        return Err("这封邮件已被其他客户端移走，请刷新".into());
    }
    if let Action::Read { seen, .. } = r.action {
        let flags = if seen {
            "+FLAGS.SILENT (\\Seen)"
        } else {
            "-FLAGS.SILENT (\\Seen)"
        };
        s.uid_store(uid.to_string(), flags)
            .map_err(|e| failure("更新已读状态", e))?;
    } else {
        let target = dest.ok_or("未找到目标邮件文件夹")?;
        let features = s.capabilities().map_err(|e| failure("检查邮箱能力", e))?;
        if !features.has_str("MOVE") {
            return Err(
                "邮箱未提供 MOVE，无法安全移动邮件。可关闭同步在本机整理，或在邮箱客户端操作"
                    .into(),
            );
        }
        s.uid_mv(uid.to_string(), target)
            .map_err(|e| failure("移动邮件", e))?;
    }
    Ok(())
}
fn flag(row: &Fetch) -> Option<(u32, bool)> {
    let flags = row.flags();
    if flags.contains(&Flag::Deleted) {
        None
    } else {
        Some((row.uid?, flags.contains(&Flag::Seen)))
    }
}
pub(super) fn execute<S: Read + Write>(
    s: &mut Session<S>,
    r: &Request,
) -> Result<Snapshot, String> {
    let need_trash = r.folder == Folder::Trash || matches!(r.action, Action::Move { .. });
    let deleted = if need_trash { Some(trash(s)?) } else { None };
    let (folder, other) = match r.folder {
        Folder::Inbox => ("INBOX", deleted.as_deref()),
        Folder::Trash => (deleted.as_deref().ok_or("未识别回收站")?, Some("INBOX")),
    };
    let write = r.action != Action::Load;
    let (validity, mut count) = select(s, folder, r.validity, write)?;
    if write {
        change(s, r, other)?;
        let refreshed = selected(s.examine(folder))?;
        if refreshed.0 != validity {
            return Err("邮件文件夹已变化，请刷新后确认操作结果".into());
        }
        count = refreshed.1;
    }
    let mut entries = Vec::new();
    if count > 0 {
        let n = r.known.len().clamp(20, 60) as u32;
        let first = count.saturating_sub(n - 1).max(1);
        let rows = s
            .fetch(format!("{first}:*"), "(UID FLAGS)")
            .map_err(|e| failure("读取最近邮件状态", e))?;
        entries.extend(rows.iter().filter_map(flag));
        entries.sort_unstable_by(|a, b| b.0.cmp(&a.0));
        entries.dedup_by_key(|entry| entry.0);
    }
    let found: HashSet<_> = entries.iter().map(|row| row.0).collect();
    let extras: BTreeSet<_> = r
        .extra
        .iter()
        .filter_map(|&(epoch, uid)| {
            (epoch == validity && uid > 0 && !found.contains(&uid)).then_some(uid)
        })
        .take(60)
        .collect();
    if !extras.is_empty() {
        let ids: Vec<_> = extras.into_iter().collect();
        let more = s
            .uid_fetch(uid_list(&ids), "(UID FLAGS)")
            .map_err(|e| failure("读取本机回收站邮件状态", e))?;
        entries.extend(
            more.iter()
                .filter_map(flag)
                .filter(|row| ids.binary_search(&row.0).is_ok()),
        );
    }
    let cache_valid = r.validity == Some(validity);
    let mut items = Vec::new();
    for &(uid, _) in &entries {
        if cache_valid && r.known.contains(&uid) {
            continue;
        }
        if let Some(body) = crate::mail::fetch::item(s, uid, &r.account)
            .map_err(|_| "读取邮件失败，请刷新后重试")?
        {
            items.push(body)
        }
    }
    Ok(Snapshot {
        entries,
        items,
        validity,
    })
}
pub(super) fn run(request: &Request) -> Result<Snapshot, String> {
    let account = &request.account;
    let password = crate::mail::secrets::load(&account.credential_key())?;
    let mut connection = crate::mail::net::connect(account, &password)?;
    let result = execute(&mut connection, request);
    let _ = connection.logout();
    result
}
