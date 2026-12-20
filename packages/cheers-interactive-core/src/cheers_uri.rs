//! Unified `cheers:` URI model shared across core, MCP, and gateway.
//!
//! Canonical single-installation form:
//! ```text
//!   cheers:workspace/<uuid>[#members]
//!   cheers:channel/<uuid>[#plan|#sessions|#cost|#activity|#members|#annotations]
//!   cheers:message/<uuid>
//!   cheers:artifact/<uuid>[?v=<n>][#L<n>[-L<n>]|#^<id>]
//!   cheers:stack/<uuid>[#<item_uuid>]
//!   cheers:annotation/<uuid>
//!   cheers:user/<uuid>
//!   cheers:bot/<uuid>
//!   cheers:host/<uuid>
//!   cheers:hostfs/<host_uuid>/<rel_path>[#L<n>[-L<n>]]
//! ```
//! Cross-installation federated form prefixes `resource/<installation_uuid>/`.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::global_uri::uuid;

pub const MAX_URI_LENGTH: usize = 2048;
pub const SCHEME: &str = "cheers:";
const MAX_SAFE_INT: i64 = 9_007_199_254_740_991;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UriParseError {
    TooLong,
    InvalidScheme,
    InvalidCharacters,
    UnknownKind,
    InvalidId,
    InvalidPath,
    InvalidQuery,
    InvalidFragment,
    UnexpectedQuery,
    UnexpectedFragment,
    Malformed,
}

impl fmt::Display for UriParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::TooLong => "uri exceeds maximum length",
            Self::InvalidScheme => "uri must start with cheers:",
            Self::InvalidCharacters => "uri contains whitespace or control characters",
            Self::UnknownKind => "unknown cheers uri kind",
            Self::InvalidId => "uri id must be a uuid",
            Self::InvalidPath => "uri relative path is invalid",
            Self::InvalidQuery => "uri query is invalid",
            Self::InvalidFragment => "uri fragment is invalid",
            Self::UnexpectedQuery => "query is not allowed for this uri kind",
            Self::UnexpectedFragment => "fragment is not allowed for this uri kind",
            Self::Malformed => "malformed cheers uri",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for UriParseError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceProjection {
    Members,
}

impl WorkspaceProjection {
    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "members" => Some(Self::Members),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Members => "members",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelProjection {
    Plan,
    Sessions,
    Cost,
    Activity,
    Members,
    Annotations,
}

impl ChannelProjection {
    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "plan" => Some(Self::Plan),
            "sessions" => Some(Self::Sessions),
            "cost" => Some(Self::Cost),
            "activity" => Some(Self::Activity),
            "members" => Some(Self::Members),
            "annotations" => Some(Self::Annotations),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Plan => "plan",
            Self::Sessions => "sessions",
            Self::Cost => "cost",
            Self::Activity => "activity",
            Self::Members => "members",
            Self::Annotations => "annotations",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineRange {
    pub start: u32,
    pub end: Option<u32>,
}

impl fmt::Display for LineRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "L{}", self.start)?;
        if let Some(end) = self.end {
            write!(f, "-L{end}")?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArtifactAnchor {
    Lines(LineRange),
    Inspectable(String),
}

impl fmt::Display for ArtifactAnchor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Lines(range) => write!(f, "{range}"),
            Self::Inspectable(id) => write!(f, "^{id}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheersUri {
    Workspace {
        id: String,
        projection: Option<WorkspaceProjection>,
    },
    Channel {
        id: String,
        projection: Option<ChannelProjection>,
    },
    Message {
        id: String,
    },
    Artifact {
        id: String,
        version: Option<i64>,
        anchor: Option<ArtifactAnchor>,
    },
    Stack {
        id: String,
        item_id: Option<String>,
    },
    Annotation {
        id: String,
    },
    User {
        id: String,
    },
    Bot {
        id: String,
    },
    Host {
        id: String,
    },
    HostFs {
        host_id: String,
        path: String,
        lines: Option<LineRange>,
    },
}

impl CheersUri {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Workspace { .. } => "workspace",
            Self::Channel { .. } => "channel",
            Self::Message { .. } => "message",
            Self::Artifact { .. } => "artifact",
            Self::Stack { .. } => "stack",
            Self::Annotation { .. } => "annotation",
            Self::User { .. } => "user",
            Self::Bot { .. } => "bot",
            Self::Host { .. } => "host",
            Self::HostFs { .. } => "hostfs",
        }
    }

    pub fn id(&self) -> &str {
        match self {
            Self::Workspace { id, .. }
            | Self::Channel { id, .. }
            | Self::Message { id }
            | Self::Artifact { id, .. }
            | Self::Stack { id, .. }
            | Self::Annotation { id }
            | Self::User { id }
            | Self::Bot { id }
            | Self::Host { id }
            | Self::HostFs { host_id: id, .. } => id,
        }
    }

    pub fn to_federated_string(&self, installation: &str) -> String {
        let canonical = self.to_string();
        let body = canonical.strip_prefix(SCHEME).unwrap_or(&canonical);
        format!("{SCHEME}resource/{installation}/{body}")
    }
}

impl fmt::Display for CheersUri {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Workspace { id, projection } => {
                write!(f, "{SCHEME}workspace/{id}")?;
                if let Some(p) = projection {
                    write!(f, "#{}", p.as_str())?;
                }
                Ok(())
            }
            Self::Channel { id, projection } => {
                write!(f, "{SCHEME}channel/{id}")?;
                if let Some(p) = projection {
                    write!(f, "#{}", p.as_str())?;
                }
                Ok(())
            }
            Self::Message { id } => write!(f, "{SCHEME}message/{id}"),
            Self::Artifact {
                id,
                version,
                anchor,
            } => {
                write!(f, "{SCHEME}artifact/{id}")?;
                if let Some(v) = version {
                    write!(f, "?v={v}")?;
                }
                if let Some(a) = anchor {
                    write!(f, "#{a}")?;
                }
                Ok(())
            }
            Self::Stack { id, item_id } => {
                write!(f, "{SCHEME}stack/{id}")?;
                if let Some(item) = item_id {
                    write!(f, "#{item}")?;
                }
                Ok(())
            }
            Self::Annotation { id } => write!(f, "{SCHEME}annotation/{id}"),
            Self::User { id } => write!(f, "{SCHEME}user/{id}"),
            Self::Bot { id } => write!(f, "{SCHEME}bot/{id}"),
            Self::Host { id } => write!(f, "{SCHEME}host/{id}"),
            Self::HostFs {
                host_id,
                path,
                lines,
            } => {
                write!(f, "{SCHEME}hostfs/{host_id}/{path}")?;
                if let Some(l) = lines {
                    write!(f, "#{l}")?;
                }
                Ok(())
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FullUri {
    pub installation: Option<String>,
    pub target: CheersUri,
}

impl FullUri {
    pub fn parse(raw: &str) -> Result<Self, UriParseError> {
        parse(raw)
    }
}

impl fmt::Display for FullUri {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.installation {
            Some(inst) => f.write_str(&self.target.to_federated_string(inst)),
            None => write!(f, "{}", self.target),
        }
    }
}

impl FromStr for FullUri {
    type Err = UriParseError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        parse(s)
    }
}

impl Serialize for FullUri {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for FullUri {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        parse(&s).map_err(serde::de::Error::custom)
    }
}

fn clean_rel_path(p: &str) -> Option<String> {
    if p.is_empty() || p.starts_with('/') || p.contains('\\') {
        return None;
    }
    if p.split('/').any(|s| s.is_empty() || s == "." || s == "..") {
        return None;
    }
    Some(p.to_owned())
}

fn parse_line_range(frag: &str) -> Option<LineRange> {
    let rest = frag.strip_prefix('L')?;
    let (a, b) = match rest.split_once("-L") {
        Some((a, b)) => (a, Some(b)),
        None => (rest, None),
    };
    if a.is_empty() || !a.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let a: u32 = a.parse().ok().filter(|n| *n >= 1)?;
    match b {
        None => Some(LineRange {
            start: a,
            end: None,
        }),
        Some(b) => {
            if b.is_empty() || !b.bytes().all(|ch| ch.is_ascii_digit()) {
                return None;
            }
            let b: u32 = b.parse().ok().filter(|n| *n >= 1)?;
            let (start, end) = if b < a { (b, a) } else { (a, b) };
            Some(LineRange {
                start,
                end: Some(end),
            })
        }
    }
}

fn valid_inspectable_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id.as_bytes()[0].is_ascii_alphanumeric()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b))
}

fn parse_version_query(query: &str) -> Result<i64, UriParseError> {
    let v = query.strip_prefix("v=").ok_or(UriParseError::InvalidQuery)?;
    if !v.as_bytes().first().is_some_and(|b| matches!(b, b'1'..=b'9'))
        || !v.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(UriParseError::InvalidQuery);
    }
    v.parse::<i64>()
        .ok()
        .filter(|n| *n > 0 && *n <= MAX_SAFE_INT)
        .ok_or(UriParseError::InvalidQuery)
}

fn require_uuid(id: &str) -> Result<String, UriParseError> {
    if uuid(id) {
        Ok(id.to_owned())
    } else {
        Err(UriParseError::InvalidId)
    }
}

pub fn parse(raw: &str) -> Result<FullUri, UriParseError> {
    if raw.len() > MAX_URI_LENGTH {
        return Err(UriParseError::TooLong);
    }
    let rest = raw.strip_prefix(SCHEME).ok_or(UriParseError::InvalidScheme)?;
    if rest.is_empty() || rest.starts_with('/') {
        return Err(UriParseError::Malformed);
    }
    if rest
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || c == '\u{7f}')
    {
        return Err(UriParseError::InvalidCharacters);
    }

    let (body, fragment) = match rest.split_once('#') {
        Some((b, f)) => (b, Some(f)),
        None => (rest, None),
    };
    let (body, query) = match body.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (body, None),
    };

    let (installation, body) = if let Some(after_res) = body.strip_prefix("resource/") {
        let (inst, remainder) = after_res.split_once('/').ok_or(UriParseError::Malformed)?;
        (Some(require_uuid(inst)?), remainder)
    } else {
        (None, body)
    };

    let (kind, tail) = body.split_once('/').ok_or(UriParseError::UnknownKind)?;
    if tail.is_empty() {
        return Err(UriParseError::Malformed);
    }

    let target = match kind {
        "workspace" => {
            if query.is_some() {
                return Err(UriParseError::UnexpectedQuery);
            }
            let id = require_uuid(tail)?;
            let projection = match fragment {
                None => None,
                Some(f) => Some(WorkspaceProjection::parse(f).ok_or(UriParseError::InvalidFragment)?),
            };
            CheersUri::Workspace { id, projection }
        }
        "channel" => {
            if query.is_some() {
                return Err(UriParseError::UnexpectedQuery);
            }
            let id = require_uuid(tail)?;
            let projection = match fragment {
                None => None,
                Some(f) => Some(ChannelProjection::parse(f).ok_or(UriParseError::InvalidFragment)?),
            };
            CheersUri::Channel { id, projection }
        }
        "message" => {
            if query.is_some() {
                return Err(UriParseError::UnexpectedQuery);
            }
            if fragment.is_some() {
                return Err(UriParseError::UnexpectedFragment);
            }
            CheersUri::Message {
                id: require_uuid(tail)?,
            }
        }
        "artifact" => {
            let id = require_uuid(tail)?;
            let version = match query {
                None => None,
                Some(q) => Some(parse_version_query(q)?),
            };
            let anchor = match fragment {
                None => None,
                Some(f) if f.starts_with('^') => {
                    let card_id = &f[1..];
                    if !valid_inspectable_id(card_id) {
                        return Err(UriParseError::InvalidFragment);
                    }
                    Some(ArtifactAnchor::Inspectable(card_id.to_owned()))
                }
                Some(f) => Some(ArtifactAnchor::Lines(
                    parse_line_range(f).ok_or(UriParseError::InvalidFragment)?,
                )),
            };
            CheersUri::Artifact {
                id,
                version,
                anchor,
            }
        }
        "stack" => {
            if query.is_some() {
                return Err(UriParseError::UnexpectedQuery);
            }
            let id = require_uuid(tail)?;
            let item_id = match fragment {
                None => None,
                Some(f) => Some(require_uuid(f)?),
            };
            CheersUri::Stack { id, item_id }
        }
        "annotation" => {
            if query.is_some() {
                return Err(UriParseError::UnexpectedQuery);
            }
            if fragment.is_some() {
                return Err(UriParseError::UnexpectedFragment);
            }
            CheersUri::Annotation {
                id: require_uuid(tail)?,
            }
        }
        "user" => {
            if query.is_some() {
                return Err(UriParseError::UnexpectedQuery);
            }
            if fragment.is_some() {
                return Err(UriParseError::UnexpectedFragment);
            }
            CheersUri::User {
                id: require_uuid(tail)?,
            }
        }
        "bot" => {
            if query.is_some() {
                return Err(UriParseError::UnexpectedQuery);
            }
            if fragment.is_some() {
                return Err(UriParseError::UnexpectedFragment);
            }
            CheersUri::Bot {
                id: require_uuid(tail)?,
            }
        }
        "host" => {
            if query.is_some() {
                return Err(UriParseError::UnexpectedQuery);
            }
            if fragment.is_some() {
                return Err(UriParseError::UnexpectedFragment);
            }
            CheersUri::Host {
                id: require_uuid(tail)?,
            }
        }
        "hostfs" => {
            if query.is_some() {
                return Err(UriParseError::UnexpectedQuery);
            }
            let (host_id_raw, rel) = tail.split_once('/').ok_or(UriParseError::InvalidPath)?;
            let host_id = require_uuid(host_id_raw)?;
            let path = clean_rel_path(rel).ok_or(UriParseError::InvalidPath)?;
            let lines = match fragment {
                None => None,
                Some(f) => Some(parse_line_range(f).ok_or(UriParseError::InvalidFragment)?),
            };
            CheersUri::HostFs {
                host_id,
                path,
                lines,
            }
        }
        _ => return Err(UriParseError::UnknownKind),
    };

    Ok(FullUri {
        installation,
        target,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    const VECTORS: &str = include_str!("../../../shared/cheers-uri-vectors.json");

    #[test]
    fn matches_shared_test_vectors() {
        let doc: Value = serde_json::from_str(VECTORS).expect("valid vectors json");
        for case in doc["valid"].as_array().expect("valid array") {
            let uri = case["uri"].as_str().expect("uri str");
            let parsed = parse(uri).unwrap_or_else(|e| panic!("expected valid {uri}: {e}"));
            assert_eq!(parsed.target.kind(), case["kind"].as_str().unwrap(), "{uri}");
            assert_eq!(parsed.target.id(), case["id"].as_str().unwrap(), "{uri}");
            assert_eq!(
                parsed.target.to_string(),
                case["canonical"].as_str().unwrap(),
                "{uri}"
            );
            assert_eq!(
                parsed.installation.as_deref(),
                case["installation"].as_str(),
                "{uri}"
            );
        }
        for raw in doc["invalid"].as_array().expect("invalid array") {
            let uri = raw.as_str().expect("invalid uri str");
            assert!(parse(uri).is_err(), "expected invalid: {uri}");
        }
    }

    #[test]
    fn federated_round_trips() {
        let id = "00000000-0000-0000-0000-000000000004";
        let inst = "11111111-1111-1111-1111-111111111111";
        let target = CheersUri::Artifact {
            id: id.to_owned(),
            version: Some(2),
            anchor: Some(ArtifactAnchor::Lines(LineRange {
                start: 10,
                end: Some(20),
            })),
        };
        let federated = target.to_federated_string(inst);
        assert_eq!(
            federated,
            "cheers:resource/11111111-1111-1111-1111-111111111111/artifact/00000000-0000-0000-0000-000000000004?v=2#L10-L20"
        );
        let parsed = parse(&federated).expect("valid federated uri");
        assert_eq!(parsed.installation.as_deref(), Some(inst));
        assert_eq!(parsed.target, target);
    }
}
