//! `polybius`: the binary crate of the ZCodium Rust port (see AGENTS.md and docs/PORTING.md).
//!
//! Until the CLI crate is ported this crate holds the coordinator's verification commands and
//! the chat screen. Module file of the coordinator.

pub mod chat;
pub mod chat_agent;
pub mod chat_approval;
pub mod chat_client;
pub mod chat_compact;
pub mod chat_config;
pub mod chat_home;
pub mod chat_mcp;
pub mod chat_memory;
pub mod chat_parts;
pub mod chat_runtime;
pub mod chat_runtime_broker;
pub mod chat_runtime_events;
pub mod chat_session;
pub mod chat_state;
pub mod chat_store;
pub mod chat_subagent;
pub mod chat_tool_view;
pub mod chat_tools;
pub mod chat_tools_exec;
pub mod chat_view;
pub mod demo_term;
