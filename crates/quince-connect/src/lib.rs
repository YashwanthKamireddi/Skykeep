//! Connections: other programs on this computer using the iCloud library through the running
//! Skykeep — an AI app over MCP first (`skykeep mcp`).
//!
//! ```text
//!  AI app ──stdio──> skykeep mcp ──private channel──> Skykeep (broker) ──> outbox ──> iCloud
//!                                                          │
//!                                                          └─ reads: the library on disk
//! ```
//!
//! - [`broker`]: in the app; decides, does and records every request.
//! - [`channel`] and [`protocol`]: the user-only channel between the two processes.
//! - [`mcp`]: the stdio MCP server an AI app starts; it holds no data and no Apple session.
//! - [`tools`], [`reads`], [`writes`]: what is offered, and how each is answered or made.
//! - [`files`] and [`photos`]: what is read of iCloud Drive and Photos, which are only read.
//! - [`policy`] and [`guard`]: what a connection may do, and the guards around it.
//! - [`words`]: what a connection did or asks, in parts the window says in its reader's language.
//!
//! Policy lives in the library and is changed only from Skykeep's own window: no tool reads
//! or writes it, signs in or out, or shares anything.

pub mod args;
pub mod broker;
pub mod channel;
pub mod dav_proto;
pub mod dav_server;
pub mod files;
pub mod guard;
pub mod mcp;
pub mod photos;
pub mod policy;
pub mod protocol;
pub mod reads;
pub mod times;
pub mod tools;
pub mod words;
pub mod writes;

#[cfg(test)]
mod tests;
