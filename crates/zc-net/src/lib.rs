//! `zc-net`: hand-written HTTP/1.1 client and server, TLS, server-sent events, WebSocket, proxies.
//!
//! Written for the ZCodium Rust port; the public contract is in docs/FOUNDATIONS.md.

pub mod body;
pub mod client;
pub mod dns;
pub mod error;
pub mod fetch;
pub mod headers;
pub mod http1;
pub mod proxy;
pub mod server;
pub mod sse;
pub mod tls;
pub mod url;
pub mod ws;
