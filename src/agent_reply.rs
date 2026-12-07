//! Select a main conversation's final reply. Its preview and full reader share a message ID.
use crate::agent_bridge::Agent;
use serde::{Deserialize, Serialize};
use serde_json::Value;

mod preview;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct ReplyText {
    pub text: String,
    #[serde(default)]
    pub turn: String,
    #[serde(default)]
    pub message_id: bool,
}

impl ReplyText {
    pub fn new(text: &str, turn: Option<&str>) -> Option<Self> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        let mut clean = String::with_capacity(text.len().min(24 * 1024));
        for c in text.chars() {
            if clean.len() + c.len_utf8() > 24 * 1024 {
                clean.push_str("\n\n…（回复过长，余下内容可在原会话中查看）");
                break;
            }
            if (c == '\n' || c == '\t' || !c.is_control())
                && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            {
                clean.push(c);
            }
        }
        if clean.trim().is_empty() {
            return None;
        }
        Some(Self {
            text: clean,
            turn: turn.unwrap_or_default().chars().take(180).collect(),
            message_id: false,
        })
    }

    pub fn preview(&self) -> String {
        let plain = preview::plain_text(&self.text);
        let one = plain.split_whitespace().collect::<Vec<_>>().join(" ");
        if one.is_empty() {
            self.text.chars().take(220).collect()
        } else {
            one.chars().take(220).collect()
        }
    }
    pub fn asks_user(&self) -> bool {
        preview::needs_answer(&preview::plain_text(&self.text))
    }
}

/// Adapted from text_blocks and parse_codex_tail in Fly Island v3.0.8.
/// Only assistant text blocks go to the island, never thinking, tool inputs or tool results.
fn text_blocks(content: &Value, kind: &str) -> Option<String> {
    let blocks = content.as_array()?;
    let text = blocks
        .iter()
        .filter(|block| block["type"] == kind)
        .filter_map(|block| block["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    (!text.trim().is_empty()).then_some(text)
}

pub(crate) fn timestamp(record: &Value) -> Option<i64> {
    let v = &record["timestamp"];
    if let Some(n) = v.as_i64() {
        return Some(if n < 10_000_000_000 {
            n.checked_mul(1000)?
        } else {
            n
        });
    }
    Some(
        chrono::DateTime::parse_from_rfc3339(v.as_str()?)
            .ok()?
            .timestamp_millis(),
    )
}

pub(crate) fn from_record(agent: Agent, r: &Value) -> Option<ReplyText> {
    transcript_reply(agent,r,false)
}

pub(crate) fn provisional_record(agent:Agent,r:&Value)->Option<ReplyText> {
    transcript_reply(agent,r,true)
}

fn transcript_reply(agent:Agent,r:&Value,provisional:bool)->Option<ReplyText> {
    let p = &r["payload"];
    if crate::agent_visibility::internal(agent, r) || crate::agent_visibility::intermediate(r) {
        return None;
    }
    match agent {
        Agent::Codex => {
            if crate::agent_visibility::intermediate(p) || p["recipient"].as_str()
                .is_some_and(|recipient| !matches!(recipient, "all" | "user"))
            {
                return None;
            }
            let final_phase = matches!(p["phase"].as_str(), Some("final_answer" | "final"))
                || matches!(p["channel"].as_str(), Some("final" | "final_answer"))
                || matches!(r["phase"].as_str(), Some("final_answer" | "final"));
            let turn = p["turn_id"].as_str().or_else(|| r["turn_id"].as_str());
            match (r["type"].as_str()?, p["type"].as_str()?) {
                ("event_msg", "agent_message") if final_phase => ReplyText::new(p["message"].as_str()?, turn),
                ("event_msg", "task_complete" | "turn_complete" | "turn_completed") => {
                    ReplyText::new(p["last_agent_message"].as_str()?, turn)
                }
                ("response_item", "message") if p["role"] == "assistant" && final_phase => {
                    ReplyText::new(&text_blocks(&p["content"], "output_text")?, turn)
                }
                _ => None,
            }
        }
        Agent::Claude | Agent::WorkBuddy
            if r["type"] == "assistant" && r["isMeta"] != true && r["isSidechain"] != true =>
        {
            let msg = &r["message"];
            if msg["model"] == "<synthetic>"
                || !(matches!(msg["stop_reason"].as_str(), Some("end_turn" | "stop_sequence" | "stop"))
                    || (provisional && msg["stop_reason"].is_null()))
                || crate::agent_visibility::intermediate(msg)
                || msg["content"]
                    .as_array()
                    .is_some_and(|b| b.iter().any(|v|matches!(v["type"].as_str(),
                        Some("tool_use" | "server_tool_use" | "tool_result"))))
            {
                return None;
            }
            let mut reply=ReplyText::new(&text_blocks(&msg["content"], "text")?, r["turn_id"].as_str().or_else(||msg["id"].as_str()))?;
            reply.message_id=r["turn_id"].is_null() && msg["id"].is_string();
            Some(reply)
        }
        Agent::WorkBuddy
            if r["type"] == "message"
                && r["role"] == "assistant"
                && (matches!(r["phase"].as_str(),Some("final"|"final_answer"))
                    || matches!(r["finish_reason"].as_str(), Some("stop" | "end_turn"))
                    || (provisional && (r["status"].is_null() || r["status"]=="completed")))
                && !r["content"].as_array().is_some_and(|b| b.iter().any(|v|
                    matches!(v["type"].as_str(), Some("function_call" | "tool_use" | "tool_result")))) =>
        {
            let mut reply=ReplyText::new(
                &text_blocks(&r["content"], "output_text").or_else(|| text_blocks(&r["content"], "text"))?,
                r["turn_id"].as_str().or_else(|| r["turnId"].as_str()).or_else(|| r["id"].as_str()),
            )?;
            reply.message_id=r["turn_id"].is_null() && r["turnId"].is_null() && r["id"].is_string();
            Some(reply)
        }
        _ => None,
    }
}

pub(crate) fn from_hook(v: &Value) -> Option<ReplyText> {
    if !matches!(v["hook_event_name"].as_str(), Some("Stop" | "AfterAgent"))
        || crate::agent_visibility::intermediate(v) {
        return None;
    }
    let turn=v["turn_id"].as_str().or_else(||v["turnId"].as_str());
    for message in [&v["last_assistant_message"],&v["last_agent_message"],&v["response"]] {
        if let Some(body)=message.as_str() {
            if let Some(reply)=ReplyText::new(body,turn){return Some(reply);}
        } else if message["role"]=="assistant" && !crate::agent_visibility::intermediate(message)
            && !matches!(message["stop_reason"].as_str(),Some("tool_use"|"pause_turn"))
            && !message["content"].as_array().is_some_and(|bs|bs.iter().any(|b|
                matches!(b["type"].as_str(),Some("tool_use"|"function_call"|"tool_result")))) {
            let body=text_blocks(&message["content"],"output_text").or_else(||text_blocks(&message["content"],"text"));
            if let Some(reply)=body.and_then(|s|ReplyText::new(&s,turn)){return Some(reply);}
        }
    }
    None
}

/// Keep the turn ID across file appends. Legacy clients omit the phase on intermediate
/// text, but repeat their final answer in task_complete. A tool's progress/last commentary
/// must never be promoted just because the turn stopped.
#[derive(Default)]
pub(crate) struct CodexTurn {
    id: String,
    review: bool,
    commentary: Option<u64>,
}

impl CodexTurn {
    fn digest(text:&str)->u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hash=DefaultHasher::new();
        text.trim().hash(&mut hash);
        hash.finish()
    }
    pub(crate) fn suppress_hook(&self, text:&str) -> bool {
        self.review || self.commentary==Some(Self::digest(text))
    }
    pub(crate) fn reply(&mut self, record: &Value) -> Option<ReplyText> {
        let p = &record["payload"];
        let kind = p["type"].as_str().unwrap_or("");
        if record["type"] == "turn_context" || matches!(kind, "turn_started" | "task_started") {
            if let Some(id) = p["turn_id"].as_str() {
                if self.id != id { self.commentary = None; self.review = false; self.id = id.chars().take(180).collect(); }
            } else if kind == "task_started" { self.id.clear(); self.commentary = None; self.review=false; }
            return None;
        }
        if kind == "entered_review_mode" { self.review=true; return None; }
        if kind == "exited_review_mode" { self.review=true; return None; }
        if self.review { return None; }
        if crate::agent_visibility::intermediate(p) {
            if let Some(text) = p["message"].as_str().map(str::to_owned)
                .or_else(|| text_blocks(&p["content"], "output_text")) { self.commentary=Some(Self::digest(&text)); }
            return None;
        }
        let mut reply = from_record(Agent::Codex, record)?;
        let terminal = matches!(kind, "task_complete" | "turn_complete" | "turn_completed");
        if terminal && self.suppress_hook(&reply.text) { return None; }
        if !terminal { self.commentary=None; }
        if reply.turn.is_empty() { reply.turn.clone_from(&self.id); }
        Some(reply)
    }
}

pub(crate) fn from_ark(v: &Value) -> Option<ReplyText> {
    let output = v["output"].as_array()?;
    let last = output.last()?;
    if last["type"] != "message" || last["role"] != "assistant"
        || crate::agent_visibility::intermediate(last) { return None; }
    let body = text_blocks(&last["content"], "output_text")?;
    ReplyText::new(&body, v["id"].as_str())
}
