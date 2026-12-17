//! Command-line interface of the session board.

pub mod availability;
pub mod cage;
pub mod checkout;
pub mod client;
pub mod commands;
pub mod context;
pub mod hook_input;
pub mod install;
pub mod json_io;
pub mod liveness;
mod logging;
pub mod procfs;
mod refusing_listener;
pub mod registry;
pub mod serve;
pub mod service;
mod sockets;
pub mod state_lock;
