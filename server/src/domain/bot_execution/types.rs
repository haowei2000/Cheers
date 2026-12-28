//! Session values shared by persistence, routing and the wire adapters.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "activity_state", rename_all = "snake_case")]
pub enum ActivityState {
    Unknown,
    Idle,
    Running,
    RequiresAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "session_close_reason", rename_all = "snake_case")]
pub enum SessionCloseReason {
    Closed,
    Revoked,
    Expired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "session_scope_type", rename_all = "snake_case")]
pub enum SessionScopeType {
    #[serde(alias = "dm")]
    Channel,
    Task,
    Workspace,
    User,
    Global,
}

impl SessionScopeType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Channel => "channel",
            Self::Task => "task",
            Self::Workspace => "workspace",
            Self::User => "user",
            Self::Global => "global",
        }
    }
}

/// A connector can confirm a live context without reporting foreground work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "runtime_session_status", rename_all = "snake_case")]
pub enum RuntimeSessionStatus {
    Active,
    Busy,
    Idle,
    Paused,
    Terminated,
    Revoked,
    Expired,
    Error,
}

impl TryFrom<&str> for RuntimeSessionStatus {
    type Error = serde::de::value::Error;

    fn try_from(raw: &str) -> Result<Self, serde::de::value::Error> {
        Self::deserialize(serde::de::value::StrDeserializer::new(raw))
    }
}

impl RuntimeSessionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Busy => "busy",
            Self::Idle => "idle",
            Self::Paused => "paused",
            Self::Terminated => "terminated",
            Self::Revoked => "revoked",
            Self::Expired => "expired",
            Self::Error => "error",
        }
    }

    pub fn lifecycle(self) -> (ActivityState, Option<SessionCloseReason>) {
        use ActivityState::{Idle, Running, Unknown};
        use SessionCloseReason::{Closed, Expired, Revoked};
        match self {
            Self::Busy => (Running, None),
            Self::Idle => (Idle, None),
            Self::Active | Self::Paused | Self::Error => (Unknown, None),
            Self::Terminated => (Unknown, Some(Closed)),
            Self::Revoked => (Unknown, Some(Revoked)),
            Self::Expired => (Unknown, Some(Expired)),
        }
    }
}

/// Compatibility field derived from the route rank, never persisted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionRole {
    Primary,
    Other,
}

impl SessionRole {
    pub fn from_primary(is_primary: bool) -> Self {
        if is_primary {
            Self::Primary
        } else {
            Self::Other
        }
    }
}
