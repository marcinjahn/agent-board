//! Command-line interface of the session board.

pub mod availability;
pub mod cage;
pub mod checkout;
pub mod claude_settings;
pub mod client;
pub mod commands;
pub mod context;
pub mod env_file;
pub mod hook_event;
pub mod hook_input;
pub mod hook_set;
pub mod install;
pub mod json_io;
pub mod liveness;
mod logging;
pub mod pr_commands;
mod pull_request_call;
mod refusing_listener;
pub mod registry;
pub mod serve;
pub mod service;
mod skill_backup;
mod sockets;
pub mod state_lock;
