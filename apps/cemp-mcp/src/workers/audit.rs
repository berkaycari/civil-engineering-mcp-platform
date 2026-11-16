//! Structured, bounded audit logging for the CEMP worker runtime.
//!
//! Converged onto the single authoritative shared audit core in
//! `cemp_adapter_api::supervision` (no duplicate ring buffer or event mirroring).

pub use cemp_adapter_api::supervision::{
    sanitize_audit_text, WorkerAuditEvent, WorkerAuditEventKind, WorkerAuditLog,
    DEFAULT_MAX_AUDIT_EVENTS,
};
