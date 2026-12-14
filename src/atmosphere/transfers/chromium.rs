//! Read Chromium's in-progress download entries when History is locked or
//! only updated on exit. No database handle, writer, copy or browser extension.
//! LevelDB log format and components/download/database/proto/download_entry.proto.
//! Decode only the download keyspace, file paths, lengths, state and timestamps.
use super::*;
use std::io::{Read, Seek, SeekFrom};
const BLOCK: usize = 32768;
const LIMIT: usize = 16 * BLOCK;
#[derive(Default)]
pub(super) struct Journal {
    seen: HashMap<PathBuf, (u64, Option<SystemTime>)>,
    tasks: HashMap<PathBuf, Task>,
    finished: HashMap<PathBuf, (i64, u64)>,
    seen_done: HashMap<PathBuf, i64>,
}
#[derive(Default)]
struct Task {
    tmp: PathBuf,
    dest: PathBuf,
    received: u64,
    total: Option<u64>,
    state: u64,
    start: i64,
    end: i64,
}
fn take<'a>(p: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (a, b) = p.split_at_checked(n)?;
    *p = b;
    Some(a)
}
fn int(p: &mut &[u8]) -> Option<u64> {
    let mut n = 0;
    for s in (0..=63).step_by(7) {
        let v = take(p, 1)?[0];
        if s == 63 && v > 1 {
            return None;
        }
        n |= u64::from(v & 127) << s;
        if v < 128 {
            return Some(n);
        }
    }
    None
}
fn span<'a>(p: &mut &'a [u8]) -> Option<&'a [u8]> {
    let n = usize::try_from(int(p)?).ok()?;
    take(p, n)
}
fn field<'a>(p: &mut &'a [u8]) -> Option<(u64, u64, &'a [u8])> {
    let tag = int(p)?;
    let mut num = 0;
    let data = match tag & 7 {
        0 => {
            num = int(p)?;
            &[][..]
        }
        1 => take(p, 8)?,
        2 => span(p)?,
        5 => take(p, 4)?,
        _ => return None,
    };
    Some((tag, num, data))
}
fn sub(mut p: &[u8], n: u64) -> Option<&[u8]> {
    while !p.is_empty() {
        let (t, _, b) = field(&mut p)?;
        if t == n * 8 + 2 {
            return Some(b);
        }
    }
    None
}
fn path(mut data: &[u8]) -> Option<PathBuf> {
    let size = u32::from_le_bytes(take(&mut data, 4)?.try_into().ok()?) as usize;
    if data.len() != size {
        return None;
    }
    let n = u32::from_le_bytes(take(&mut data, 4)?.try_into().ok()?) as usize;
    if !(3..=32767).contains(&n) {
        return None;
    }
    let text = String::from_utf16(
        &take(&mut data, n * 2)?
            .chunks_exact(2)
            .map(|s| u16::from_le_bytes([s[0], s[1]]))
            .collect::<Vec<_>>(),
    )
    .ok()?;
    if text.contains('\0') || text.as_bytes().get(2..)?.contains(&b':') {
        return None;
    }
    let v = PathBuf::from(text);
    local_path(&v).then_some(v)
}
fn task(data: &[u8]) -> Option<Task> {
    let mut p = sub(sub(data, 1)?, 4)?;
    let mut v = Task::default();
    while !p.is_empty() {
        let (t, n, b) = field(&mut p)?;
        match t {
            80 if (1..=i64::MAX as u64).contains(&n) => v.total = Some(n),
            106 => v.tmp = path(b)?,
            114 => v.dest = path(b)?,
            120 => v.received = n,
            128 => v.start = n as i64,
            136 => v.end = n as i64,
            160 if n != 0 => return None,
            168 => v.state = n,
            _ => {}
        }
    }
    if v.dest.file_name().is_none() || v.start <= 0 || v.received > i64::MAX as u64 {
        return None;
    }
    v.total = v.total.filter(|n| *n >= v.received);
    Some(v)
}
fn batch(mut record: &[u8], out: &mut impl FnMut(Task)) -> Option<()> {
    take(&mut record, 8)?;
    let count = u32::from_le_bytes(take(&mut record, 4)?.try_into().ok()?);
    for _ in 0..count {
        let op = take(&mut record, 1)?[0];
        let key = span(&mut record)?;
        if op == 0 {
            continue;
        }
        if op != 1 {
            return None;
        }
        let value = span(&mut record)?;
        let Some(i) = key.iter().position(|&b| b == b'_') else {
            continue;
        };
        if i == 0
            || i > 5
            || !key[..i].iter().all(u8::is_ascii_digit)
            || !key[i..].starts_with(b"_download,")
        {
            continue;
        }
        if let Some(t) = task(value) {
            out(t)
        }
    }
    Some(())
}
fn crc32c(p: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in p {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = (crc >> 1) ^ ((0u32.wrapping_sub(crc & 1)) & 0x82f63b78)
        }
    }
    (!crc).rotate_right(15).wrapping_add(0xa282ead8)
}
fn records(bytes: &[u8], mut out: impl FnMut(Task)) {
    let mut pending = None::<Vec<u8>>;
    for mut p in bytes.chunks(BLOCK) {
        while p.len() >= 7 {
            let n = u16::from_le_bytes([p[4], p[5]]) as usize;
            if n == 0 || n > p.len() - 7 {
                break;
            }
            let (chunk, rest) = p.split_at(7 + n);
            p = rest;
            let body = &chunk[7..];
            let kind = chunk[6];
            if kind == 1 && !body.windows(10).any(|s| s == b"_download,") {
                pending = None;
                continue;
            }
            if chunk[..4] != crc32c(&chunk[6..]).to_le_bytes() {
                pending = None;
                continue;
            }
            match kind {
                1 => {
                    pending = None;
                    let _ = batch(body, &mut out);
                }
                2 => pending = Some(body.to_vec()),
                3 | 4 => {
                    if let Some(mut data) = pending.take() {
                        if data.len() + n <= 128 * 1024 {
                            data.extend_from_slice(body);
                            if kind == 4 {
                                let _ = batch(&data, &mut out);
                            } else {
                                pending = Some(data)
                            }
                        }
                    }
                }
                _ => pending = None,
            }
        }
    }
}
impl Journal {
    fn read(&mut self, log: &Path, root: &Path, since: i64) {
        let Ok(mut f) = std::fs::File::open(log) else {
            return;
        };
        let Ok(m) = f.metadata() else { return };
        let stamp = (m.len(), m.modified().ok());
        if self.seen.get(log) == Some(&stamp) {
            return;
        }
        let offset = m.len().saturating_sub(LIMIT as u64).div_ceil(BLOCK as u64) * BLOCK as u64;
        if f.seek(SeekFrom::Start(offset)).is_err() {
            return;
        }
        let mut buf = Vec::with_capacity((m.len() - offset) as usize);
        if f.take(m.len() - offset).read_to_end(&mut buf).is_err() {
            return;
        }
        let now = browser_time() / 1000;
        records(&buf, |t| {
            if t.dest.starts_with(root) || t.tmp.starts_with(root) || t.start > now + 3000 {
                return;
            }
            if t.state == 1 {
                if t.end > since && t.end <= now + 3000 && self.finished.len() < 128 {
                    let time = self.finished.entry(t.dest.clone()).or_default();
                    *time = (*time).max((t.end, t.received.max(t.total.unwrap_or(0))));
                }
            } else if t.state == 0
                && t.tmp
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("crdownload"))
                && (t.start >= since || now - t.start < 86400000)
                && self.tasks.len() < 128
            {
                self.tasks.insert(t.tmp.clone(), t);
            }
        });
        self.seen.insert(log.to_owned(), stamp);
    }
    pub(super) fn scan(
        &mut self,
        profiles: &[PathBuf],
        since: i64,
        files: &mut Files,
    ) -> Option<PathBuf> {
        let mut current = Vec::new();
        for root in profiles.iter().filter_map(|db| db.parent()) {
            let Ok(list) = std::fs::read_dir(root.join("shared_proto_db")) else {
                continue;
            };
            let mut logs: Vec<_> = list
                .flatten()
                .filter_map(|f| {
                    let p = f.path();
                    if p.extension()? != "log"
                        || !p.file_stem()?.to_str()?.bytes().all(|c| c.is_ascii_digit())
                        || !f.file_type().ok()?.is_file()
                    {
                        return None;
                    }
                    Some(p)
                })
                .take(64)
                .collect();
            logs.sort();
            for log in logs.into_iter().rev().take(2).rev() {
                self.read(&log, root, since / 1000);
                current.push(log)
            }
        }
        self.seen.retain(|log, _| current.contains(log));
        self.tasks.retain(|tmp, t| {
            let Some((bytes, modified)) = info(tmp) else {
                return false;
            };
            let part = files.entry(tmp.clone()).or_insert_with(|| Part {
                bytes,
                modified,
                ..Default::default()
            });
            if part.dest != t.dest {
                part.dest = t.dest.clone();
                part.existing = info(&t.dest);
            }
            if let Some(total) = t.total {
                part.total = Some(total);
                // Chromium may preallocate the file. Only a completed rename owns 100%.
                part.bytes = if bytes >= total && t.received < total {
                    t.received
                } else {
                    bytes.max(t.received)
                };
            } else {
                part.bytes = part.bytes.max(t.received)
            }
            true
        });
        let now = browser_time() / 1000;
        let mut result = None;
        self.finished.retain(|dest, (stamp, size)| {
            if now - *stamp > 15000 {
                return false;
            }
            if info(dest).is_some_and(|(n, _)| n >= *size)
                && self.seen_done.get(dest).is_none_or(|s| *s < *stamp)
            {
                if result.as_ref().is_none_or(|(_, s)| *s < *stamp) {
                    result = Some((dest.clone(), *stamp))
                }
                self.seen_done.insert(dest.clone(), *stamp);
                return false;
            }
            self.seen_done.get(dest).is_none_or(|s| *s < *stamp)
        });
        self.seen_done.retain(|_, stamp| now - *stamp < 20000);
        result.map(|(p, _)| p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn browser_journal_127_rejects_truncation_and_bad_checksums() {
        assert_eq!(
            crc32c(b"123456789"),
            0xe3069283u32.rotate_right(15).wrapping_add(0xa282ead8)
        );
        assert_eq!(int(&mut &[0x80; 10][..]), None);
        assert_eq!(span(&mut &[5, 1, 2][..]), None);
        let mut data = vec![0u8; 8];
        data.extend(1u32.to_le_bytes());
        data.extend(b"\x01\x0c1_download,a\x03abc");
        let mut chunk = vec![0u8; 4];
        chunk.extend((data.len() as u16).to_le_bytes());
        chunk.push(1);
        chunk.extend(data);
        let crc = crc32c(&chunk[6..]);
        chunk[..4].copy_from_slice(&crc.to_le_bytes());
        for n in 0..=chunk.len() {
            records(&chunk[..n], |_| panic!("invalid record accepted"));
        }
        chunk[0] ^= 1;
        records(&chunk, |_| panic!("corrupt entry accepted"));
    }
}
