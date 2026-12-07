use super::{event, Observation};
use crate::agent_bridge::{Agent, Stage};
use crate::agent_reply::{from_record, timestamp};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::SystemTime,
};

const DAY: i64 = 86_400_000;
#[derive(Default)]
struct Header {
    hidden: bool,
    id: String,
    origin:crate::agent_conversation::Origin,
}
fn header(agent: Agent, file:&mut fs::File) -> Header {
    let mut line=Vec::new();
    let mut reader=BufReader::new(file.take(2 * 1024 * 1024));
    if reader.read_until(b'\n',&mut line).is_err() { return Header{hidden:true,..Default::default()}; }
    let Ok(v)=serde_json::from_slice::<serde_json::Value>(&line) else {
        return Header{hidden:!line.is_empty() && !line.ends_with(b"\n"),..Default::default()};
    };
    let id = [ &v, &v["metadata"], &v["payload"] ].iter().find_map(|r| {
        ["conversationId","conversation_id","chatId","chat_id"].iter()
            .find_map(|key| r[*key].as_str().filter(|s| !s.is_empty() && s.len()<=180))
    }).unwrap_or("").to_owned();
    Header{hidden:crate::agent_visibility::internal(agent,&v),id,..Default::default()}
}
pub(super) fn main_transcript(agent: Agent, file:&mut fs::File) -> bool {
    !header(agent,file).hidden
}
#[derive(Default)]
pub(super) struct Transcripts {
    directory: Option<PathBuf>,
    discovered: i64,
    files: Vec<PathBuf>,
    positions: HashMap<PathBuf, (u64, u64, Option<SystemTime>)>,
    headers: HashMap<PathBuf, Header>,
    pending: HashMap<PathBuf, Observation>,
}
impl Transcripts {
    /// WorkBuddy may finish writing a message before executing another tool. Its separate
    /// conversation-completed observation confirms the final candidate, including on startup.
    pub(super) fn completed(&mut self,id:&str,at:i64,notify:bool,out:&mut Vec<Observation>){
        self.pending.retain(|path,sample|{
            let same=sample.event.session==id || path.file_stem().and_then(|s|s.to_str())==Some(id);
            if !same || at<sample.at { return true; }
            out.push(Observation{event:sample.event.clone(),at,notify});
            false
        });
    }
    pub(super) fn read(
        &mut self,
        root: &Path,
        agent: Agent,
        now: i64,
        notify: bool,
        hidden: &HashSet<String>,
        out: &mut Vec<Observation>,
    ) {
        let dir = root.join("projects");
        if self.directory.as_deref() != Some(&dir) || now.saturating_sub(self.discovered) >= 6_000 {
            self.directory = Some(dir.clone());
            self.discovered = now;
            let mut found = Vec::new();
            for group in fs::read_dir(&dir).into_iter().flatten().flatten() {
                if !group
                    .file_type()
                    .is_ok_and(|k| k.is_dir() && !k.is_symlink())
                {
                    continue;
                }
                for entry in fs::read_dir(group.path()).into_iter().flatten().flatten() {
                    let path = entry.path();
                    if path.extension().is_none_or(|e| e != "jsonl")
                        || path.file_stem().and_then(|v|v.to_str()).is_some_and(|s|hidden.contains(s))
                        || !entry
                            .file_type()
                            .is_ok_and(|k| k.is_file() && !k.is_symlink())
                    {
                        continue;
                    }
                    let Ok(modified) = entry.metadata().and_then(|v| v.modified()) else {
                        continue;
                    };
                    if now.saturating_sub(
                        chrono::DateTime::<chrono::Utc>::from(modified).timestamp_millis(),
                    ) <= DAY
                    {
                        found.push((modified, path));
                    }
                }
            }
            found.sort_unstable_by(|a, b| b.0.cmp(&a.0));
            self.files = found.into_iter().take(48).map(|(_, p)| p).collect();
            let keep: HashSet<_> = self.files.iter().collect();
            self.positions.retain(|path, _| keep.contains(path));
            self.headers.retain(|path, _| keep.contains(path));
            self.pending.retain(|path, _| keep.contains(path));
        }
        for path in &self.files {
            if path.file_stem().and_then(|v|v.to_str()).is_some_and(|s|hidden.contains(s)){
                self.pending.remove(path);
                continue;
            }
            let Ok(meta) = fs::metadata(path) else {
                continue;
            };
            let size = meta.len();
            let modified = meta.modified().ok();
            let prior = self.positions.get(path).copied();
            if prior.is_some_and(|(_, len, mt)| len == size && mt == modified) {
                continue;
            }
            let offset = prior
                .filter(|(_, len, _)| *len < size)
                .map_or(0, |(n, _, _)| n);
            let from = offset.max(size.saturating_sub(768 * 1024));
            let Ok(mut file) = fs::File::open(path) else {
                continue;
            };
            if prior.is_none_or(|(_,size,_)| size>=meta.len() || size==0) {
                self.headers.remove(path);
                self.pending.remove(path);
            }
            let header=self.headers.entry(path.clone()).or_insert_with(||header(agent,&mut file));
            // A partially written first record will be retried on the next append.
            if header.hidden {
                self.headers.remove(path);
                self.positions.insert(path.clone(),(0,size,modified));
                continue;
            }
            if file.seek(SeekFrom::Start(from)).is_err() {
                continue;
            }
            let mut bytes = Vec::new();
            if file.take(size - from).read_to_end(&mut bytes).is_err() {
                continue;
            }
            let end = bytes.iter().rposition(|&c| c == b'\n').map_or(0, |n| n + 1);
            let skip = if from > offset {
                bytes[..end]
                    .iter()
                    .position(|&c| c == b'\n')
                    .map_or(end, |n| n + 1)
            } else {
                0
            };
            self.positions
                .insert(path.clone(), (from + end as u64, size, modified));
            let mut batch = Vec::new();
            for line in bytes[skip..end].split(|&c| c == b'\n') {
                let Ok(r) = serde_json::from_slice::<serde_json::Value>(line) else {
                    continue;
                };
                if crate::agent_visibility::internal(agent,&r) || r["isMeta"]==true {continue;}
                if header.origin.title.is_empty() && (r["type"]=="user" || r["role"]=="user"){
                    if let Ok(text)=std::str::from_utf8(line){header.origin.set_transcript_prompt(text);}
                }
                let Some(at) = timestamp(&r) else { continue };
                if now.saturating_sub(at) > DAY {
                    continue;
                }
                let explicit_id=crate::agent_visibility::conversation_id(agent,&r);
                let id = explicit_id.filter(|_|header.id.is_empty() || r["conversationId"].is_string()
                        || r["conversation_id"].is_string() || r["chat_id"].is_string() || r["chatId"].is_string())
                    .or_else(|| (!header.id.is_empty()).then_some(header.id.as_str()))
                    .or_else(|| path.file_stem()?.to_str())
                    .unwrap_or("");
                if id.is_empty() || id.len() > 180 || hidden.contains(id) {
                    continue;
                }
                let kind=r["type"].as_str().unwrap_or("");
                let terminal=matches!(kind,"turn_complete"|"turn_completed"|"task_complete"|"turn_end")
                    || (kind=="system" && r["subtype"]=="turn_duration")
                    || (kind=="result" && r["subtype"]=="success" && r["is_error"]!=true);
                if terminal {
                    if let Some(mut pending)=self.pending.remove(path) {
                        pending.at=at;
                        pending.notify=notify && now.abs_diff(at)<120_000;
                        batch.push(pending);
                    }
                    continue;
                }
                let mut reply=from_record(agent,&r);
                let mut provisional=false;
                if reply.is_none() {
                    // Older exporters write text before the terminal marker. Hold a single
                    // candidate, discard it if followed by a tool call or a new user turn.
                    reply=crate::agent_reply::provisional_record(agent,&r);
                    provisional=reply.is_some();
                }
                if matches!(kind,"assistant"|"user"|"tool"|"message"|"function_call"|"function_call_output"|
                    "tool_use"|"tool_result"|"tool_call"|"tool_call_output"|"reasoning"|"analysis"|
                    "turn_started"|"task_started"|"turn_aborted"|"error") {
                    self.pending.remove(path);
                }
                let Some(reply)=reply else {continue;};
                let mut item = event(agent, id, r["cwd"].as_str().unwrap_or(""), Stage::Complete);
                item.origin.merge(&header.origin);
                if let Some(host)=r["entrypoint"].as_str(){item.origin.host=host.chars().take(64).collect();}
                item.reply = Some(reply);
                let sample=Observation {
                    event: item,
                    at,
                    notify: notify && now.abs_diff(at) < 120_000,
                };
                if provisional {self.pending.insert(path.clone(),sample);} else {batch.push(sample);}
            }
            // Restore recent turns silently; do not replay old popups on startup.
            if !notify {
                let skip=batch.len().saturating_sub(12);out.extend(batch.into_iter().skip(skip));
            } else {
                out.extend(batch);
            }
        }
    }
}
