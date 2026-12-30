//! Validation/normalization for a resource-context bundle SUPPLIED BY A BOT
//! (docs/design/RESOURCE_CONTEXT.md — the "Bot / Manual pick" producer).
//!
//! A bot attaches a bundle to a message it posts (via the `post_message` MCP
//! tool → `channel.messages.create`). Unlike the gateway-assembled F2 handoff
//! bundle, this is **untrusted input**, so it is normalized before persistence:
//!
//! - only READ resource verbs are allowed (a bundle is a list of things to
//!   *read*; a write verb has no meaning as context and must never ride along);
//! - the item count is capped;
//! - `origin` is stamped `"bot"`, ignoring anything the client sent — a bot must
//!   not be able to spoof an `"handoff"` / `"human"` provenance.
//!
//! Safety of the *contents* is still enforced at pull time: the consuming bot
//! re-authorizes every ref as itself (`Principal::bot`), so a bundle can only
//! point at things — reading them remains consumer-governed. This module is
//! defense-in-depth against garbage / write-verb abuse / provenance spoofing.

use serde_json::{json, Map, Value};

/// Max items kept from a bot-supplied bundle; extra items are dropped.
const MAX_ITEMS: usize = 16;

/// Resource verbs a context ref may name — the READ side of the resource
/// registry (`server/src/resource/mod.rs`). Write verbs are intentionally
/// excluded: a context bundle is a read list.
const READ_VERBS: &[&str] = &[
    "resource.resolve",
    "channel.info",
    "channel.members",
    "channel.context",
    "channel.messages",
    "channel.messages.index",
    "channel.messages.by-seq",
    "channel.messages.search",
    "channel.activity.read",
    "channel.annotations.read",
    "channel.stacks.get",
    "channel.files",
    "channel.files.read",
    "channel.artifacts.read",
    "channel.plan.read",
    "channel.usage.read",
    "channel.commands.read",
    "channel.sessions.read",
    "fs.ls",
    "fs.read",
];

fn is_read_verb(verb: &str) -> bool {
    READ_VERBS.contains(&verb)
}

/// Normalize a bot-supplied context bundle. Returns `None` when the input is
/// absent/malformed or nothing survives filtering (caller then stores NULL).
///
/// Accepts either the full bundle object `{ "items": [...] }` or a bare items
/// array — the MCP tool wraps the agent's `context` array as `{items}`, but
/// being lenient here keeps the contract forgiving.
pub fn sanitize_bot_bundle(raw: &Value) -> Option<Value> {
    let items = raw
        .get("items")
        .and_then(Value::as_array)
        .or_else(|| raw.as_array())?;

    let mut out: Vec<Value> = Vec::new();
    for item in items {
        if out.len() >= MAX_ITEMS {
            break;
        }
        let Some(obj) = item.as_object() else {
            continue;
        };
        let verb = obj.get("verb").and_then(Value::as_str).unwrap_or_default();
        if !is_read_verb(verb) {
            continue;
        }
        // Rebuild each item from known fields only — drops any stray keys and
        // guarantees the shape the renderer/consumer expects.
        let mut clean = Map::new();
        clean.insert("verb".into(), json!(verb));
        if let Some(params) = obj.get("params").filter(|v| v.is_object()) {
            clean.insert("params".into(), params.clone());
        }
        if let Some(label) = obj.get("label").and_then(Value::as_str) {
            clean.insert("label".into(), json!(label));
        }
        if let Some(kind) = obj.get("kind").and_then(Value::as_str) {
            clean.insert("kind".into(), json!(kind));
        }
        out.push(Value::Object(clean));
    }

    if out.is_empty() {
        return None;
    }
    // Stamp provenance ourselves — never trust a client-supplied `origin`.
    Some(json!({ "origin": "bot", "items": out }))
}

/// Max chars kept in a chip `label` — bound what a client can inflate the message
/// row / task frame with. (No `preview` cap any more: bundles carry references
/// only; the inline-snapshot path is deprecated.)
const MAX_LABEL_CHARS: usize = 200;
/// Drop an item whose `params` serialize larger than this (a bundle ref's params
/// are small locators; anything huge is abuse).
const MAX_PARAMS_CHARS: usize = 8000;

/// Verbs a HUMAN may reference: every read verb, plus `workspace.read` — the
/// remote-workspace REFERENCE (a locator naming which bot + path), which humans
/// legitimately pick from another bot's workspace. The receiving bot resolves it
/// live under its own `workspace_read` grant (docs/design/RESOURCE_CONTEXT.md P3);
/// bots don't produce it. (`workspace.file`, the old inline-snapshot verb, is
/// deprecated and no longer admitted — only old persisted rows still carry it.)
pub(crate) fn is_human_verb(verb: &str) -> bool {
    is_read_verb(verb) || verb == "workspace.read"
}

/// Normalize a HUMAN-supplied context bundle (the composer / in-panel pickers).
/// Same spine as [`sanitize_bot_bundle`] — read verbs only, item cap, `origin`
/// stamped `"human"` (never trust the client's `origin`/`from`) — but the human
/// allowlist also admits `workspace.read` (the remote-workspace reference). Write
/// verbs are dropped so a bundle can never carry an executable instruction into an
/// agent's prompt. Returns `None` when nothing survives.
///
/// Every surviving item is a pure REFERENCE (verb + params); no inline content is
/// kept. The old `preview` snapshot (from the deprecated `workspace.file` pick) is
/// DROPPED here — remote-workspace files now resolve as a `workspace.read` reference
/// the target bot pulls live under its own permission, so bundles never ship file
/// bodies. Callers still authorize per target ([`finalize_bundle_for_target`]).
pub fn sanitize_human_bundle(raw: &Value) -> Option<Value> {
    let items = raw
        .get("items")
        .and_then(Value::as_array)
        .or_else(|| raw.as_array())
        .map(Vec::as_slice)
        .or_else(|| {
            raw.get("interaction")
                .filter(|event| cheers_mcp_server::interactive::validate_interaction(event).is_ok())
                .map(|_| &[][..])
        })?;

    let mut out: Vec<Value> = Vec::new();
    for item in items {
        if out.len() >= MAX_ITEMS {
            break;
        }
        let Some(obj) = item.as_object() else {
            continue;
        };
        let verb = obj.get("verb").and_then(Value::as_str).unwrap_or_default();
        if !is_human_verb(verb) {
            continue;
        }
        let mut clean = Map::new();
        clean.insert("verb".into(), json!(verb));
        if let Some(params) = obj.get("params").filter(|v| v.is_object()) {
            if params.to_string().len() > MAX_PARAMS_CHARS {
                continue; // oversized params → drop the whole item
            }
            clean.insert("params".into(), params.clone());
        }
        if let Some(label) = obj.get("label").and_then(Value::as_str) {
            let trimmed: String = label.chars().take(MAX_LABEL_CHARS).collect();
            clean.insert("label".into(), json!(trimmed));
        }
        if let Some(kind) = obj.get("kind").and_then(Value::as_str) {
            clean.insert("kind".into(), json!(kind));
        }
        // No inline content: a bundle carries references only (any client-supplied
        // `preview` is dropped — the deprecated snapshot path). Remote-workspace
        // files resolve live via a `workspace.read` reference the target pulls.
        out.push(Value::Object(clean));
    }

    let interaction = raw
        .get("interaction")
        .filter(|value| cheers_mcp_server::interactive::validate_interaction(value).is_ok());
    if out.is_empty() && interaction.is_none() {
        return None;
    }
    let mut bundle = json!({ "origin": "human", "items": out });
    if let Some(event) = interaction {
        bundle["interaction"] = event.clone();
    }
    Some(bundle)
}

/// Return a copy of `bundle` with every item's `preview` removed — the
/// member-facing (persisted + broadcast) form. Members never see snapshot content
/// in the UI (chips render label/kind only); the full-preview copy goes solely to
/// the authorized target bot's task frame. `None`/non-bundle input passes through.
pub fn strip_previews(bundle: &Value) -> Value {
    let Some(items) = bundle.get("items").and_then(Value::as_array) else {
        return bundle.clone();
    };
    let stripped: Vec<Value> = items
        .iter()
        .map(|item| {
            let mut obj = item.as_object().cloned().unwrap_or_default();
            obj.remove("preview");
            Value::Object(obj)
        })
        .collect();
    let mut top = bundle.as_object().cloned().unwrap_or_default();
    top.insert("items".into(), Value::Array(stripped));
    Value::Object(top)
}

/// Extract the item list from any bundle shape (bot / human / handoff) for
/// merging. Returns an empty vec when there are none.
pub fn bundle_items(bundle: &Value) -> Vec<Value> {
    bundle
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// Drop later items whose `(verb, params)` already appeared (first occurrence
/// wins — e.g. a manual plan pick beats the auto handoff plan). Order-preserving.
pub fn dedup_items_by_verb_params(items: &mut Vec<Value>) {
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    items.retain(|it| {
        let key = format!(
            "{}|{}",
            it.get("verb").and_then(|v| v.as_str()).unwrap_or_default(),
            it.get("params").map(|p| p.to_string()).unwrap_or_default(),
        );
        seen.insert(key)
    });
}

/// **Deliver-time** finalization of a bundle for ONE target consumer — the single
/// step both the human→bot dispatch and the bot→bot handoff run (docs/design/
/// RESOURCE_CONTEXT.md: pickup and handoff are one primitive, unified here). For
/// each item, re-authorize against the TARGET: a channel-scoped ref is kept only
/// if the target can `authorize_channel_read` its `params.channel_id` (fallback =
/// the dispatch channel, which the target was mentioned in) — so a target's prompt
/// never lists a resource it couldn't pull itself. Then de-dup by `(verb, params)`.
/// This is orthogonal to produce-time `sanitize_*` (per-producer trust) and to
/// pull-time re-auth (the final gate); all three compose.
pub async fn finalize_bundle_for_target(
    db: &sqlx::PgPool,
    bundle: &Value,
    target: crate::resource::Principal,
    fallback_channel: uuid::Uuid,
) -> Value {
    let mut kept: Vec<Value> = Vec::new();
    for item in bundle_items(bundle) {
        let cid = item_channel(&item, fallback_channel);
        if crate::resource::authorize_channel_read(db, &target, cid)
            .await
            .is_ok()
        {
            kept.push(item);
        }
    }
    finish_target_bundle(bundle, target, kept)
}

/// Transactional finalization shares the read-authority query and output shape.
/// A missing membership drops that reference; a failed query aborts admission
/// rather than permanently freezing an empty context after a storage outage.
pub(crate) async fn finalize_bundle_for_target_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    bundle: &Value,
    target: crate::resource::Principal,
    fallback_channel: uuid::Uuid,
) -> Result<Value, crate::errors::AppError> {
    let mut kept = Vec::new();
    for item in bundle_items(bundle) {
        let cid = item_channel(&item, fallback_channel);
        match crate::resource::authorize_channel_read_tx(tx, &target, cid).await {
            Ok(_) => kept.push(item),
            Err((code, message)) if code == "INTERNAL_ERROR" => {
                return Err(crate::errors::AppError::Internal(message));
            }
            Err(_) => {}
        }
    }
    Ok(finish_target_bundle(bundle, target, kept))
}

fn item_channel(item: &Value, fallback: uuid::Uuid) -> uuid::Uuid {
    item.get("params")
        .and_then(|params| params.get("channel_id"))
        .and_then(Value::as_str)
        .and_then(|id| id.parse().ok())
        .unwrap_or(fallback)
}

fn finish_target_bundle(
    bundle: &Value,
    target: crate::resource::Principal,
    mut kept: Vec<Value>,
) -> Value {
    dedup_items_by_verb_params(&mut kept);
    let mut top = bundle.as_object().cloned().unwrap_or_default();
    top.insert("items".into(), Value::Array(kept));
    if top
        .get("interaction")
        .and_then(|v| v.get("botId"))
        .and_then(Value::as_str)
        != Some(target.principal_id.to_string().as_str())
    {
        top.remove("interaction");
    }
    Value::Object(top)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_read_verbs_and_stamps_origin() {
        let raw = json!({
            "origin": "handoff", // must be ignored / overwritten
            "items": [
                { "verb": "channel.plan.read", "params": {"channel_id": "c"}, "label": "Plan", "kind": "plan" },
                { "verb": "channel.activity.read", "params": {"channel_id": "c"} }
            ]
        });
        let out = sanitize_bot_bundle(&raw).expect("bundle survives");
        assert_eq!(out["origin"], json!("bot"), "origin must be stamped 'bot'");
        assert_eq!(out["items"].as_array().unwrap().len(), 2);
        assert_eq!(out["items"][0]["label"], json!("Plan"));
    }

    #[test]
    fn drops_write_and_unknown_verbs() {
        let raw = json!({ "items": [
            { "verb": "channel.messages.create" },   // write → dropped
            { "verb": "fs.write" },                    // write → dropped
            { "verb": "totally.bogus" },               // unknown → dropped
            { "verb": "fs.read", "params": {"path": "x"} } // read → kept
        ]});
        let out = sanitize_bot_bundle(&raw).expect("one read verb survives");
        let items = out["items"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["verb"], json!("fs.read"));
    }

    #[test]
    fn caps_item_count() {
        let items: Vec<Value> = (0..40).map(|_| json!({ "verb": "channel.info" })).collect();
        let out = sanitize_bot_bundle(&json!({ "items": items })).unwrap();
        assert_eq!(out["items"].as_array().unwrap().len(), MAX_ITEMS);
    }

    #[test]
    fn empty_or_all_dropped_is_none() {
        assert!(sanitize_bot_bundle(&json!({ "items": [] })).is_none());
        assert!(sanitize_bot_bundle(&json!({ "items": [ {"verb": "fs.write"} ] })).is_none());
        assert!(sanitize_bot_bundle(&json!({ "nope": 1 })).is_none());
    }

    #[test]
    fn accepts_bare_array() {
        let out = sanitize_bot_bundle(&json!([ { "verb": "channel.info" } ])).unwrap();
        assert_eq!(out["items"].as_array().unwrap().len(), 1);
    }

    // ── human bundle ────────────────────────────────────────────────────────

    #[test]
    fn human_stamps_origin_and_rejects_client_provenance() {
        let raw = json!({
            "origin": "handoff", // spoof attempt — must be overwritten
            "from": { "type": "bot", "id": "attacker" },
            "items": [ { "verb": "channel.plan.read", "params": {"channel_id": "c"}, "label": "Plan", "kind": "plan" } ]
        });
        let out = sanitize_human_bundle(&raw).expect("survives");
        assert_eq!(out["origin"], json!("human"), "origin forced to human");
        assert!(out.get("from").is_none(), "client `from` dropped");
    }

    #[test]
    fn human_drops_write_verbs_and_snapshot_keeps_workspace_read() {
        let raw = json!({ "items": [
            { "verb": "fs.rm", "params": {"path": "x"} },      // write → dropped
            { "verb": "channel.messages.create" },              // write → dropped
            { "verb": "fs.read", "params": {"path": "y"} },     // read → kept
            { "verb": "workspace.file", "params": {"bot_id": "b", "path": "old.rs"} }, // deprecated → dropped
            { "verb": "workspace.read", "params": {"bot_id": "b", "path": "m.rs"},
              "label": "m.rs", "kind": "file", "preview": { "text": "code" } } // ref kept, preview stripped
        ]});
        let out = sanitize_human_bundle(&raw).expect("survives");
        let verbs: Vec<&str> = out["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["verb"].as_str().unwrap())
            .collect();
        assert_eq!(verbs, vec!["fs.read", "workspace.read"]);
        // The stray client-supplied snapshot is NOT carried onto the wire bundle.
        assert!(
            out["items"][1].get("preview").is_none(),
            "preview dropped: {out}"
        );
    }

    #[test]
    fn human_truncates_label() {
        let raw = json!({ "items": [
            { "verb": "workspace.read", "params": {"bot_id":"b","path":"p"},
              "label": "L".repeat(500) }
        ]});
        let out = sanitize_human_bundle(&raw).unwrap();
        assert_eq!(
            out["items"][0]["label"].as_str().unwrap().chars().count(),
            MAX_LABEL_CHARS
        );
    }

    #[test]
    fn human_drops_oversized_params_item() {
        let big = "x".repeat(MAX_PARAMS_CHARS + 100);
        let raw = json!({ "items": [ { "verb": "fs.read", "params": {"path": big} } ] });
        assert!(
            sanitize_human_bundle(&raw).is_none(),
            "oversized params item dropped"
        );
    }

    #[test]
    fn strip_previews_removes_only_preview() {
        // `strip_previews` stays defensive: an old persisted row (or any stray
        // producer) with a `preview` still gets it removed for the member-facing copy.
        let full = json!({ "origin": "human", "items": [
            { "verb": "workspace.file", "params": {"bot_id":"b","path":"p"},
              "label": "p", "kind": "file", "preview": { "text": "secret" } }
        ]});
        let row = strip_previews(&full);
        assert!(
            row["items"][0].get("preview").is_none(),
            "row copy strips preview"
        );
        assert_eq!(row["items"][0]["label"], json!("p"), "keeps label/locator");
        assert_eq!(row["origin"], json!("human"));
    }
}
