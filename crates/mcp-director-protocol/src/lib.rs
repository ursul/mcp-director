//! MCP Director protocol types and helpers.
//!
//! This crate re-exports the core MCP protocol types and adds helpers for
//! namespacing aggregated tools, resources, and prompts.
//!
//! # Examples
//! ```rust
//! use mcp_director_protocol::namespace::NamespaceStrategy;
//!
//! let strategy = NamespaceStrategy::Prefix;
//! let full = strategy.format_name("server", "tool");
//! assert_eq!(full, "server__tool");
//!
//! let (server, tool) = strategy.parse_name(&full);
//! assert_eq!(server.as_deref(), Some("server"));
//! assert_eq!(tool, "tool");
//! ```
pub mod aggregated;
pub mod namespace;

pub use rmcp::*;
