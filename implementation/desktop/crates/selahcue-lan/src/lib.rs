//! SelahCue LAN control core (FR-118/119/120; ADR-0009).
//!
//! The transport-independent heart of the operator↔controller link:
//! - [`protocol`] — the JSON wire messages (commands, events, auth frames) + version.
//! - [`rbac`] — roles, permissions, and the single [`rbac::authorize`] choke point.
//! - [`session`] — device pairing and constant-time-authenticated sessions.
//!
//! The TLS-pinned WebSocket transport that carries these messages is layered on top
//! separately (subsequent batch) so this core stays pure and exhaustively testable.

#![forbid(unsafe_code)]

mod json_failure;
pub mod link;
pub mod local_endpoint;
pub mod protocol;
pub mod rbac;
pub mod session;

pub use json_failure::{JsonFailure, JsonFailureKind};
pub use link::{LinkState, LinkStatus};
pub use rbac::{authorize, Permission, Role};
pub use session::{DeviceId, PairingError, Session, SessionRegistry, SessionToken};

// The TLS-pinned WebSocket transport (async) — only with the `server` feature.
#[cfg(feature = "server")]
pub mod admission;
#[cfg(feature = "server")]
pub mod client;
#[cfg(feature = "server")]
pub mod pinning;
#[cfg(feature = "server")]
pub mod server;
#[cfg(feature = "server")]
pub mod tls;
#[cfg(feature = "server")]
mod wire;

#[cfg(feature = "server")]
pub use client::{ControlClient, PairingCredentials};
#[cfg(feature = "server")]
pub use pinning::{CertPin, PinnedServerVerifier};
#[cfg(feature = "server")]
pub use server::{
    generate_pairing_code, generate_token, ControlServer, Handler, Reply, MAX_MESSAGE_BYTES,
};
#[cfg(feature = "server")]
pub use tls::{client_config, server_config, SelfSigned, TransportError};

// An export page (FR-139) must be a frame the control link can carry.
#[cfg(feature = "server")]
const _: () = assert!(protocol::MAX_PLAN_DOCUMENT_PAGE_BYTES <= server::MAX_MESSAGE_BYTES);
