//! Scope is supplied by the client. A title, working directory or opaque session ID never
//! determines whether a conversation belongs in the user's inbox.
use crate::agent_bridge::Agent;
use serde_json::Value;

fn populated(v: &Value) -> bool {
    v.as_str().is_some_and(|s| !s.trim().is_empty())
}

pub(crate) fn internal_source(source: &Value) -> bool {
    if let Some(source) = source.as_object() {
        return ["subagent", "subAgent", "internal"]
            .iter()
            .any(|k| source.get(*k).is_some_and(|v| !v.is_null()))
            || source.get("type").is_some_and(internal_source);
    }
    let Some(s) = source.as_str() else {
        return false;
    };
    let s = s.trim();
    if s.starts_with('{') || s.starts_with('"') {
        return serde_json::from_str::<Value>(s).is_ok_and(|v| internal_source(&v));
    }
    let name = s.to_ascii_lowercase().replace('-', "_");
    matches!(
        name.as_str(),
        "subagent"
            | "sub_agent"
            | "internal"
            | "guardian"
            | "guardian_review"
            | "memory_consolidation"
            | "thread_spawn"
            | "review"
            | "compact"
            | "background"
    ) || name.starts_with("subagent_")
        || name.starts_with("internal_")
}

pub(crate) fn internal_thread_source(s: &str) -> bool {
    !matches!(s.trim().trim_matches('"'), "" | "null" | "user")
}

pub(crate) fn internal(agent: Agent, v: &Value) -> bool {
    let check = |m: &Value| {
        if [
            "isSidechain",
            "is_sidechain",
            "isSubagent",
            "is_subagent",
            "isBackground",
            "is_background",
            "isInternal",
        ]
        .iter()
        .any(|k| m[*k] == true)
            || [
                "parentThreadId",
                "parent_thread_id",
                "parentSessionId",
                "parent_session_id",
                "parentConversationId",
                "parent_conversation_id",
                "parentToolUseId",
                "parent_tool_use_id",
            ]
            .iter()
            .any(|k| populated(&m[*k]))
            || (matches!(agent, Agent::Claude | Agent::Codex)
                && (populated(&m["agent_id"]) || populated(&m["agentId"])))
            || internal_source(&m["source"])
            || internal_source(&m["session_source"])
            || internal_source(&m["thread_source"])
        {
            return true;
        }
        if agent == Agent::Codex {
            // Codex gives explicit user threads the "user" source. Other named sources are
            // feature-owned threads, including guardian_review, agents and memory jobs.
            if m["thread_source"]
                .as_str()
                .is_some_and(internal_thread_source)
                || m["threadSource"]
                    .as_str()
                    .is_some_and(internal_thread_source)
                || populated(&m["agent_nickname"])
                || populated(&m["agent_role"])
            {
                return true;
            }
        }
        false
    };
    check(v)
        || ["metadata", "session_meta", "sessionMeta"]
            .iter()
            .any(|k| check(&v[*k]))
        || (v["type"] == "session_meta" && check(&v["payload"]))
}

pub(crate) fn conversation_id(agent: Agent, record: &Value) -> Option<&str> {
    let keys: &[&str] = match agent {
        Agent::Codex => &[
            "thread_id",
            "threadId",
            "conversation_id",
            "session_id",
            "sessionId",
        ],
        Agent::WorkBuddy => &[
            "conversation_id",
            "conversationId",
            "chat_id",
            "chatId",
            "thread_id",
            "threadId",
            "session_id",
            "sessionId",
        ],
        _ => &["session_id", "sessionId", "thread_id", "threadId"],
    };
    keys.iter()
        .find_map(|key| record[*key].as_str().filter(|s| !s.is_empty()))
}

pub(crate) fn intermediate(v: &Value) -> bool {
    matches!(
        v["status"].as_str(),
        Some(
            "streaming"
                | "in_progress"
                | "running"
                | "incomplete"
                | "cancelled"
                | "failed"
                | "pending"
        )
    ) || ["phase", "channel"].iter().any(|k| {
        v[*k]
            .as_str()
            .is_some_and(|s| !matches!(s, "" | "final" | "final_answer" | "assistant" | "output"))
    })
}
