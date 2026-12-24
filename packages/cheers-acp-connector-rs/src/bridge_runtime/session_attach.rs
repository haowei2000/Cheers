//! Attaching a session that started outside Cheers (a Codex thread, a Claude
//! Code session) to a Cheers session.
//!
//! Resolve finds the referenced id in the Agent's own ACP `session/list`;
//! attach binds it to a `provider_session_key` and `session/load`s it. Unlike a
//! normal resume, attach never falls back to `session/new`: a silently fresh
//! context would look like the user's conversation but not contain it.

use super::*;
use cheers_bridge_protocol::session_ref::{AttachMode, SessionRef, SessionSource};
use cheers_bridge_protocol::SessionHistoryEntry;

/// Transcript size cap. Past it the oldest turns are dropped, keeping the
/// recent context that matters most when picking a session back up.
const MAX_HISTORY_BYTES: usize = 4 * 1024 * 1024;
const MAX_HISTORY_ENTRIES: usize = 2000;

/// Upper bound on `session/list` pages walked per resolve. codex-acp pages ~25
/// sessions, so this covers ~1250 recent sessions without an unbounded scan.

/// The app whose sessions this Agent can attach, or `None` when the Agent,
/// its capabilities or local policy rule attaching out. The one gate shared by
/// the `ready` advertisement, resolve, and attach.
pub(super) fn session_attach_source(
    initialize: &Value,
    policy: &LocalPolicy,
) -> Option<SessionSource> {
    let caps = AgentCapabilities::from_initialize(Some(initialize));
    if !(caps.load_session && caps.list_sessions && policy.sessions.load) {
        return None;
    }
    initialize
        .get("agentInfo")
        .and_then(|info| info.get("name"))
        .and_then(Value::as_str)
        .and_then(SessionSource::from_agent_name)
}

/// The synthetic task a `runtime_session_control` create/resume/attach runs
/// session setup with — it has no message, only the session's identity.
pub(super) fn session_control_task(
    request_id: &str,
    session: &RuntimeSessionControlSession,
) -> TaskCommand {
    TaskCommand {
        task_id: session
            .task_scope_id
            .clone()
            .unwrap_or_else(|| request_id.to_string()),
        execution: None,
        channel_id: session.primary_scope_id.clone().unwrap_or_default(),
        msg_id: session.id.clone(),
        provider_session_key: session.provider_session_key.clone(),
        session_id: Some(session.id.clone()),
        trigger: None,
        trigger_message: None,
        attachments: Vec::new(),
        pinned: Vec::new(),
        cwd: session.cwd.clone(),
        additional_dirs: session.additional_dirs.clone(),
        context_bundle: None,
        session_config: session.session_config.clone(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Speaker {
    User,
    Agent,
}

/// The conversation an attach's `session/load` replays, collected until the
/// load fence. Only user and agent message text is kept: thoughts and tool
/// calls are the Agent's working notes, not the conversation.
pub(super) struct HistoryCapture {
    session_id: String,
    channel_id: String,
    provider_session_key: String,
    native_id: String,
    cwd: String,
    turns: Vec<SessionHistoryEntry>,
}

impl HistoryCapture {
    fn push(&mut self, speaker: Speaker, message_id: Option<&str>, text: &str) {
        let role = match speaker {
            Speaker::User => "user",
            Speaker::Agent => "agent",
        };
        match self.turns.last_mut() {
            // ACP messageId separates consecutive messages by the same speaker.
            // Older agents omit it, so their adjacent chunks remain one turn.
            Some(last) if last.role == role && last.message_id.as_deref() == message_id => {
                last.content.push_str(text)
            }
            _ => self.turns.push(SessionHistoryEntry {
                role: role.into(),
                content: text.to_string(),
                message_id: message_id.map(str::to_string),
            }),
        }
    }

    fn bounded_entries(&self) -> Vec<SessionHistoryEntry> {
        let mut entries: Vec<_> = self
            .turns
            .iter()
            .filter(|turn| !turn.content.trim().is_empty())
            .cloned()
            .collect();
        let mut size = entries
            .iter()
            .map(|turn| turn.content.len() + 128)
            .sum::<usize>();
        while size > MAX_HISTORY_BYTES && entries.len() > 1 {
            let removed = entries.remove(0);
            size -= removed.content.len() + 128;
        }
        if entries.len() > MAX_HISTORY_ENTRIES {
            entries.drain(..entries.len() - MAX_HISTORY_ENTRIES);
        }
        if let Some(first) = entries.first_mut() {
            let max_content =
                MAX_HISTORY_BYTES.saturating_sub(128 + self.native_id.len() + self.cwd.len());
            if first.content.len() > max_content {
                let mut start = first.content.len() - max_content;
                while !first.content.is_char_boundary(start) {
                    start += 1;
                }
                first.content = first.content[start..].to_string();
            }
        }
        entries
    }

    fn to_markdown(&self) -> Option<String> {
        let entries = self.bounded_entries();
        let turns: Vec<String> = entries
            .iter()
            .map(|turn| {
                let heading = if turn.role == "user" { "User" } else { "Agent" };
                format!("## {heading}\n\n{}\n", turn.content.trim())
            })
            .collect();
        if turns.is_empty() {
            return None;
        }
        let header = format!(
            "# Imported session history\n\nAgent session `{}` · `{}`\n",
            self.native_id, self.cwd
        );
        let omitted_before_limit = self
            .turns
            .iter()
            .filter(|turn| !turn.content.trim().is_empty())
            .count()
            - entries.len();
        let mut start = 0;
        let mut size = header.len() + turns.iter().map(|turn| turn.len() + 1).sum::<usize>();
        while size > MAX_HISTORY_BYTES && start + 1 < turns.len() {
            size -= turns[start].len() + 1;
            start += 1;
        }
        let mut markdown = header;
        if omitted_before_limit + start > 0 {
            markdown.push_str(&format!(
                "\n_{} earlier turns omitted._\n",
                omitted_before_limit + start
            ));
        }
        for turn in &turns[start..] {
            markdown.push('\n');
            markdown.push_str(turn);
        }
        Some(markdown)
    }
}

impl RuntimeContext {
    /// One ACP page for an owner-facing picker. No transcript content leaves the host.
    pub(super) async fn list_attachable_sessions(
        &self,
        cursor: Option<&str>,
    ) -> Result<Value, (String, String)> {
        let source = self.attach_source().await.ok_or_else(|| {
            (
                "E_UNSUPPORTED".into(),
                "this agent cannot list and load sessions".into(),
            )
        })?;
        let page = self
            .adapter
            .lock()
            .await
            .list_sessions(cursor)
            .await
            .map_err(|error| ("E_AGENT".into(), error.to_string()))?;
        let sessions: Vec<Value> = page
            .sessions
            .into_iter()
            .map(|info| {
                let cwd = info.get("cwd").and_then(Value::as_str).unwrap_or_default();
                let cwd_error = self.validate_backend_cwd(cwd).err();
                json!({
                    "session_id": info.get("sessionId"),
                    "title": info.get("title"),
                    "cwd": cwd,
                    "updated_at": info.get("updatedAt"),
                    "cwd_allowed": cwd_error.is_none(),
                    "cwd_error": cwd_error,
                })
            })
            .collect();
        Ok(json!({ "source": source, "sessions": sessions, "next_cursor": page.next_cursor }))
    }

    /// Keep a replayed message for an attach in progress. Returns whether
    /// `acp_session_id` is being captured (its update needs no other handling).
    pub(super) async fn capture_history(
        &self,
        acp_session_id: &str,
        kind: &str,
        update: &Value,
    ) -> bool {
        let mut captures = self.shared.history_captures.lock().await;
        let Some(capture) = captures.get_mut(acp_session_id) else {
            return false;
        };
        let speaker = match kind {
            "user_message_chunk" => Speaker::User,
            "agent_message_chunk" => Speaker::Agent,
            _ => return true,
        };
        if let Some(text) = text_from_content(update.get("content").unwrap_or(&Value::Null)) {
            capture.push(
                speaker,
                update.get("messageId").and_then(Value::as_str),
                &text,
            );
        }
        true
    }

    /// The load fence for `acp_session_id` arrived: send its transcript, if any.
    pub(super) async fn finish_history_capture(&self, acp_session_id: &str) -> anyhow::Result<()> {
        let Some(capture) = self
            .shared
            .history_captures
            .lock()
            .await
            .remove(acp_session_id)
        else {
            return Ok(());
        };
        let Some(markdown) = capture.to_markdown() else {
            return Ok(());
        };
        let entries = capture.bounded_entries();
        let short_id: String = capture.native_id.chars().take(8).collect();
        self.io
            .send_data(DataOutbound::SessionHistory {
                v: BRIDGE_PROTOCOL_VERSION,
                session_id: capture.session_id,
                channel_id: capture.channel_id,
                provider_session_key: capture.provider_session_key,
                provider_session_id: capture.native_id,
                filename: format!("session-history-{short_id}.md"),
                markdown,
                entries,
                acp_capability: None,
            })
            .await
    }

    async fn attach_source(&self) -> Option<SessionSource> {
        let initialize = self.adapter.lock().await.initialize_response()?;
        session_attach_source(&initialize, &self.config.policy)
    }

    /// `workspace_req` op `session_resolve`: find `reference` in this Agent's
    /// `session/list`. Read-only — reports metadata, never transcript content.
    pub(super) async fn resolve_session(
        &self,
        reference: &SessionRef,
    ) -> Result<Value, (String, String)> {
        let fail = |code: &str, message: String| Err((code.to_string(), message));
        if reference.mode != AttachMode::Live {
            return fail(
                "E_UNSUPPORTED",
                "only live session references resolve on a connector".into(),
            );
        }
        match self.attach_source().await {
            Some(source) if source == reference.source => {}
            Some(_) => {
                return fail(
                    "E_SOURCE_MISMATCH",
                    "this agent cannot load sessions from that app".into(),
                )
            }
            None => {
                return fail(
                    "E_UNSUPPORTED",
                    "this agent or local policy does not allow attaching sessions".into(),
                )
            }
        }

        let mut cursor: Option<String> = None;
        let mut visited = std::collections::HashSet::new();
        let found = loop {
            // Lock per page so a long walk never stalls other sessions' turns.
            let page = self
                .adapter
                .lock()
                .await
                .list_sessions(cursor.as_deref())
                .await
                .map_err(|error| ("E_AGENT".to_string(), error.to_string()))?;
            let found = page.sessions.into_iter().find(|info| {
                info.get("sessionId")
                    .and_then(Value::as_str)
                    .is_some_and(|id| id.eq_ignore_ascii_case(&reference.native_id))
            });
            if found.is_some() {
                break found;
            }
            match page.next_cursor {
                Some(next) if visited.insert(next.clone()) => cursor = Some(next),
                Some(_) => {
                    return fail("E_AGENT", "agent returned a repeated session cursor".into())
                }
                None => break None,
            }
        };
        let Some(info) = found else {
            return fail(
                "E_NOT_FOUND",
                "the agent on this host has no such session".into(),
            );
        };

        let cwd = info.get("cwd").and_then(Value::as_str).unwrap_or_default();
        // Attach loads the session in its own cwd, so it must pass the same
        // gate as any Backend-chosen cwd. Report rather than fail: the UI
        // explains which root the host owner would have to allow.
        let cwd_error = self.validate_backend_cwd(cwd).err();
        Ok(json!({
            "session_id": info.get("sessionId").cloned().unwrap_or(Value::Null),
            "cwd": cwd,
            "additional_directories": info
                .get("additionalDirectories")
                .cloned()
                .unwrap_or_else(|| json!([])),
            "title": info.get("title").cloned().unwrap_or(Value::Null),
            "updated_at": info.get("updatedAt").cloned().unwrap_or(Value::Null),
            "cwd_allowed": cwd_error.is_none(),
            "cwd_error": cwd_error,
        }))
    }

    /// `runtime_session_control` action `attach`: bind the Agent's existing
    /// session `provider_session_id` to `provider_session_key` and load it.
    pub(super) async fn attach_session(
        &self,
        request_id: &str,
        session: &RuntimeSessionControlSession,
    ) -> anyhow::Result<String> {
        let native_id = session
            .provider_session_id
            .as_deref()
            .filter(|id| !id.is_empty())
            .ok_or_else(|| anyhow!("attach requires provider_session_id"))?;
        if self.attach_source().await.is_none() {
            return Err(anyhow!(
                "this agent or local policy does not allow attaching sessions"
            ));
        }
        // session_start_options would fall back to default_cwd on a rejected
        // cwd; loading someone's session in a different directory is wrong, so
        // reject up front instead.
        let cwd = session
            .cwd
            .as_deref()
            .ok_or_else(|| anyhow!("attach requires the session's cwd"))?;
        self.validate_backend_cwd(cwd)
            .map_err(|reason| anyhow!("session cwd rejected by local policy: {reason}"))?;
        let key = &session.provider_session_key;
        if let Some(bound) = self.state.lock().await.get(&self.account_id, key) {
            if bound != native_id {
                return Err(anyhow!("{key} is already bound to another agent session"));
            }
        }

        let task = session_control_task(request_id, session);
        if let Some(desired) = &task.session_config {
            self.shared
                .session_configs
                .lock()
                .await
                .remember(key, desired.clone());
        }
        let options = self.session_start_options(&task).await?;
        // Capture the replay `session/load` streams before it answers; the run
        // loop drains it after this returns, up to the fence injected below.
        self.shared.history_captures.lock().await.insert(
            native_id.to_string(),
            HistoryCapture {
                session_id: session.id.clone(),
                channel_id: task.channel_id.clone(),
                provider_session_key: key.clone(),
                native_id: native_id.to_string(),
                cwd: cwd.to_string(),
                turns: Vec::new(),
            },
        );
        let loaded = {
            let mut adapter = self.adapter.lock().await;
            adapter.load_session(native_id, options).await
        };
        let loaded = match loaded {
            Ok(loaded) => loaded,
            Err(error) => {
                self.shared.history_captures.lock().await.remove(native_id);
                return Err(error);
            }
        };
        self.adapter
            .lock()
            .await
            .inject_fence(native_id.to_string())
            .await;
        // Bind only after a successful load, so a failed attach leaves no
        // pointer for the next turn to resume.
        self.report_session_snapshot(&loaded.metadata).await;
        self.state
            .lock()
            .await
            .set(&self.account_id, key, native_id)
            .await?;
        self.reconcile_session_config(key, native_id).await?;
        self.report_provider_session(key, native_id, Some(cwd))
            .await?;
        Ok(native_id.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn capture() -> HistoryCapture {
        HistoryCapture {
            session_id: "session-1".into(),
            channel_id: "channel-1".into(),
            provider_session_key: "cheers:session:session-1".into(),
            native_id: "01a1422e".into(),
            cwd: "/work".into(),
            turns: Vec::new(),
        }
    }

    #[test]
    fn empty_replay_has_no_transcript() {
        let mut history = capture();
        history.push(Speaker::Agent, None, "   ");
        assert!(history.to_markdown().is_none());
    }

    #[test]
    fn replay_keeps_distinct_messages_from_the_same_speaker() {
        let mut history = capture();
        history.push(Speaker::User, Some("first"), "first ");
        history.push(Speaker::User, Some("first"), "question");
        history.push(Speaker::User, Some("second"), "follow-up");
        history.push(Speaker::Agent, None, "answer ");
        history.push(Speaker::Agent, None, "continued");
        let entries = history.bounded_entries();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].content, "first question");
        assert_eq!(entries[1].content, "follow-up");
        assert_eq!(entries[2].content, "answer continued");
    }

    #[test]
    fn oversized_history_keeps_the_most_recent_turns() {
        let mut history = capture();
        let big = "x".repeat(MAX_HISTORY_BYTES / 2);
        history.push(Speaker::User, None, &format!("first {big}"));
        history.push(Speaker::Agent, None, &format!("second {big}"));
        history.push(Speaker::User, None, "latest question");
        let markdown = history.to_markdown().unwrap();
        assert!(markdown.len() <= MAX_HISTORY_BYTES, "{}", markdown.len());
        assert!(markdown.contains("_1 earlier turns omitted._"));
        assert!(!markdown.contains("first x"));
        assert!(markdown.contains("latest question"));
    }

    #[test]
    fn one_oversized_turn_still_fits_the_history_file() {
        let mut history = capture();
        history.push(
            Speaker::Agent,
            Some("large"),
            &"x".repeat(MAX_HISTORY_BYTES + 100),
        );
        assert!(history.to_markdown().unwrap().len() <= MAX_HISTORY_BYTES);
        assert!(history.bounded_entries()[0].content.len() < MAX_HISTORY_BYTES);
    }
}
