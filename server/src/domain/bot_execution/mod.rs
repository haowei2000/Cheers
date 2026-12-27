//! Business rules for agent execution, independent of transport and login sessions.
pub(crate) mod authorization;
pub(crate) mod execution_context;
pub(crate) mod host_bindings;
pub mod hosts;
pub mod interactions;
pub mod mcp_check;
pub(crate) mod pairing;
pub mod routing;
pub mod sessions;
pub mod turns;
mod types;
