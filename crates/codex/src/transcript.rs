//! What the user typed in a Codex session, read back from its rollout file
//! (`~/.codex/sessions/…/rollout-….jsonl`, the hooks' `transcript_path`).

use std::io::{BufRead, BufReader};
use std::path::Path;

/// The prompts the user sent in the session written to `path`, oldest
/// first, at most the newest `keep` of them. Empty when the file cannot be
/// read.
///
/// Codex 0.172 and later write each one as a completed `UserMessage` item;
/// earlier versions as a `user_message` event. A file with the first kind
/// is read by those alone, so a version that wrote both does not count each
/// prompt twice. Only lines that name one of the two are parsed: a long
/// session's file is mostly tool output.
pub fn prompt_history(path: &Path, keep: usize) -> Vec<String> {
    let Ok(file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    let mut events = Vec::new();
    for line in BufReader::new(file).lines() {
        let Ok(line) = line else {
            break;
        };
        if line.contains("\"UserMessage\"") {
            if let Some(text) = user_item(&line) {
                items.push(text);
            }
        } else if line.contains("\"user_message\"")
            && let Some(text) = user_event(&line)
        {
            events.push(text);
        }
    }
    let mut prompts = if items.is_empty() { events } else { items };
    prompts.retain(|p| !p.trim().is_empty() && !injected(p));
    let over = prompts.len().saturating_sub(keep);
    prompts.drain(..over);
    prompts
}

/// `{"type":"event_msg","payload":{"type":"item_completed","item":
/// {"type":"UserMessage","content":[{"type":"text","text":…}]}}}`: its text
/// parts, one after another.
fn user_item(line: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(line).ok()?;
    let payload = v.get("payload")?;
    if payload.get("type")?.as_str()? != "item_completed" {
        return None;
    }
    let item = payload.get("item")?;
    if item.get("type")?.as_str()? != "UserMessage" {
        return None;
    }
    let parts: Vec<&str> = item
        .get("content")?
        .as_array()?
        .iter()
        .filter(|c| c.get("type").and_then(|t| t.as_str()) == Some("text"))
        .filter_map(|c| c.get("text")?.as_str())
        .collect();
    (!parts.is_empty()).then(|| parts.join("\n"))
}

/// `{"type":"event_msg","payload":{"type":"user_message","message":…}}`.
fn user_event(line: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(line).ok()?;
    if v.get("type")?.as_str()? != "event_msg" {
        return None;
    }
    let payload = v.get("payload")?;
    if payload.get("type")?.as_str()? != "user_message" {
        return None;
    }
    Some(payload.get("message")?.as_str()?.to_string())
}

/// Context Codex sends as a user message of its own, not typed by anyone.
fn injected(text: &str) -> bool {
    let text = text.trim_start();
    [
        "<environment_context>",
        "<user_instructions>",
        "# AGENTS.md instructions",
    ]
    .iter()
    .any(|tag| text.starts_with(tag))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A rollout file of these lines, removed when dropped.
    struct File(std::path::PathBuf);

    impl File {
        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for File {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn file(lines: &[serde_json::Value]) -> File {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "giverny-codex-rollout-{}-{}.jsonl",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let body: String = lines.iter().map(|l| format!("{l}\n")).collect();
        std::fs::write(&path, body).unwrap();
        File(path)
    }

    fn item(text: &str) -> serde_json::Value {
        json!({"type": "event_msg", "payload": {"type": "item_completed",
            "item": {"type": "UserMessage", "content": [{"type": "text", "text": text}]}}})
    }

    fn event(text: &str) -> serde_json::Value {
        json!({"type": "event_msg", "payload": {"type": "user_message", "message": text}})
    }

    #[test]
    fn reads_completed_user_items_in_order() {
        let f = file(&[
            json!({"type": "response_item", "payload": {"type": "message", "role": "user",
                "content": [{"type": "input_text", "text": "<environment_context>x</environment_context>"}]}}),
            item("fix the build\nthen test"),
            json!({"type": "event_msg", "payload": {"type": "item_completed",
                "item": {"type": "AgentMessage", "content": [{"type": "Text", "text": "done"}]}}}),
            item("and lint"),
        ]);
        assert_eq!(
            prompt_history(f.path(), 200),
            ["fix the build\nthen test", "and lint"]
        );
    }

    #[test]
    fn older_files_are_read_by_their_events_and_never_twice() {
        let old = file(&[event("one"), event("two")]);
        assert_eq!(prompt_history(old.path(), 200), ["one", "two"]);
        let both = file(&[event("one"), item("one"), event("two"), item("two")]);
        assert_eq!(prompt_history(both.path(), 200), ["one", "two"]);
    }

    #[test]
    fn keeps_the_newest_and_skips_injected_context() {
        let f = file(&[
            item("<environment_context>cwd</environment_context>"),
            item("a"),
            item("b"),
            item("c"),
        ]);
        assert_eq!(prompt_history(f.path(), 2), ["b", "c"]);
        assert!(prompt_history(Path::new("/nonexistent/rollout.jsonl"), 2).is_empty());
    }
}
