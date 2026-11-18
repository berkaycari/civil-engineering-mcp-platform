//! Host-side worker runtime infrastructure for CEMP (M4).
//!
//! Owns the trusted worker registry, platform/runtime discovery, secure process
//! launching, environment isolation, stdio JSON Lines IPC framing, handshake and
//! capability negotiation, operation lifecycle orchestration, timeout/cancellation
//! handling, reconciliation, crash/restart policies, and structured audit logging.

pub mod audit;
pub mod autocad;
pub mod process;
pub mod registry;
pub mod rfem;
pub mod runtime;
pub mod sap2000;

pub use audit::*;
pub use autocad::*;
pub use process::*;
pub use registry::*;
pub use rfem::*;
pub use runtime::*;
pub use sap2000::*;
