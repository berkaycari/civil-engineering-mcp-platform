//! `SAP-H1` — Runtime ownership, host readiness, transient state isolation, error classification, and solve reconciliation gate.

use crate::sap2000_hardening::h0_inventory::{Sap2000LicenseTier, Sap2000SessionOwnershipMode};
use crate::Sap2000UnitPreset;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Action requested against a SAP2000 worker/COM session.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000SessionAction {
    InspectReadOnly,
    Preview,
    MutateModel,
    RunSolve,
    ExtractResults,
}

/// Complete identity of a live or isolated SAP2000 session (`SAP-H1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000SessionIdentity {
    pub session_id: String,
    pub install_path: String,
    pub process_id: u32,
    pub process_start_utc: String,
    pub workspace_dir: String,
    pub model_file: String,
    pub model_sha256: Option<String>,
    pub host_build: String,
    pub oapi_version: String,
    pub license_tier: Sap2000LicenseTier,
    pub ownership: Sap2000SessionOwnershipMode,
    pub quarantined: bool,
    pub quarantine_reason: Option<String>,
}

/// Snapshot of mutable session-scoped OAPI state captured before and after transient operations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000TransientStateSnapshot {
    pub present_units: Sap2000UnitPreset,
    pub selected_output_cases: Vec<String>,
    pub selected_output_combos: Vec<String>,
    pub case_run_flags: BTreeMap<String, bool>,
    pub model_locked: bool,
    pub current_model_file: String,
    pub active_selection_names: Vec<String>,
}

/// Guard verifying that transient state mutations (units, output selection, active selection)
/// are fully restored before reusing a session; otherwise marks the session for quarantine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000TransientStateGuard {
    pub session_id: String,
    pub before: Sap2000TransientStateSnapshot,
    pub after_restoration: Option<Sap2000TransientStateSnapshot>,
}

/// Specific discrepancy found during transient state restoration verification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000StateRestorationReport {
    pub restored_cleanly: bool,
    pub quarantine_required: bool,
    pub mismatches: Vec<String>,
}

impl Sap2000TransientStateGuard {
    /// Verifies that every guarded transient field matches the pre-operation snapshot.
    pub fn verify_restoration(&self) -> Sap2000StateRestorationReport {
        let Some(after) = &self.after_restoration else {
            return Sap2000StateRestorationReport {
                restored_cleanly: false,
                quarantine_required: true,
                mismatches: vec![
                    "post-operation state restoration snapshot was not captured".to_string()
                ],
            };
        };

        let mut mismatches = Vec::new();
        if self.before.present_units != after.present_units {
            mismatches.push(format!(
                "present_units changed from {:?} to {:?}",
                self.before.present_units, after.present_units
            ));
        }
        if self.before.selected_output_cases != after.selected_output_cases {
            mismatches.push("selected_output_cases differed after restoration".to_string());
        }
        if self.before.selected_output_combos != after.selected_output_combos {
            mismatches.push("selected_output_combos differed after restoration".to_string());
        }
        if self.before.case_run_flags != after.case_run_flags {
            mismatches.push("case_run_flags differed after restoration".to_string());
        }
        if self.before.model_locked != after.model_locked {
            mismatches.push(format!(
                "model_locked changed from {} to {}",
                self.before.model_locked, after.model_locked
            ));
        }
        if !self
            .before
            .current_model_file
            .eq_ignore_ascii_case(&after.current_model_file)
        {
            mismatches.push(format!(
                "current_model_file changed from '{}' to '{}'",
                self.before.current_model_file, after.current_model_file
            ));
        }
        if self.before.active_selection_names != after.active_selection_names {
            mismatches.push("active_selection_names differed after restoration".to_string());
        }

        let clean = mismatches.is_empty();
        Sap2000StateRestorationReport {
            restored_cleanly: clean,
            quarantine_required: !clean,
            mismatches,
        }
    }
}

/// Structured host/COM failure taxonomy (`SAP-H1`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000HostFailureKind {
    MissingComRegistration,
    LicenseDenial,
    IncompatibleHost,
    ElevationMismatch,
    StaleOrDuplicateInstance,
    NativeDialogBlocking,
    WorkerCrash,
    RequestTimeout,
    SessionQuarantined,
    OwnershipViolation,
    ReconciliationRequired,
}

/// Structured error returned when a host, ownership, or state-isolation check blocks execution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000HostFailure {
    pub kind: Sap2000HostFailureKind,
    pub code: String,
    pub message: String,
    pub recoverable_via_reset: bool,
    pub requires_reconciliation: bool,
}

/// Cancellation and disconnect outcome distinguishing clean stop vs unknown final state.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sap2000CancellationOutcome {
    CancelledCleanly,
    NativeStopUnsupported,
    UnknownFinalState,
}

/// Reconciled model status proven by reopening the artifact and reading back case statuses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ReconciledState {
    pub reopened_model_file: String,
    pub observed_sha256: String,
    pub model_locked: bool,
    pub all_target_cases_finished: bool,
    pub unfinished_cases: Vec<String>,
}

/// Gate blocking retries after an interrupted/timed-out/disconnected solve until readback
/// proves the artifact and case completion state (`SAP-H1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ReconciliationGate {
    pub operation_id: String,
    pub model_file: String,
    pub pre_run_sha256: String,
    pub target_cases: Vec<String>,
    pub cancellation_outcome: Sap2000CancellationOutcome,
    pub reconciled: Option<Sap2000ReconciledState>,
}

impl Sap2000ReconciliationGate {
    /// Returns `Ok(())` only if an interrupted solve has been reopened and reconciled.
    pub fn check_retry_allowed(&self) -> Result<(), Sap2000HostFailure> {
        let Some(rec) = &self.reconciled else {
            return Err(Sap2000HostFailure {
                kind: Sap2000HostFailureKind::ReconciliationRequired,
                code: "SAP2000_RECONCILIATION_REQUIRED".to_string(),
                message: format!(
                    "Operation '{}' ended with {:?}; reopen '{}' and reconcile case statuses before retrying.",
                    self.operation_id, self.cancellation_outcome, self.model_file
                ),
                recoverable_via_reset: false,
                requires_reconciliation: true,
            });
        };

        if rec.observed_sha256.trim().is_empty() {
            return Err(Sap2000HostFailure {
                kind: Sap2000HostFailureKind::ReconciliationRequired,
                code: "SAP2000_RECONCILIATION_INCOMPLETE".to_string(),
                message: "Reconciliation requires a verified post-reopen SHA-256 digest."
                    .to_string(),
                recoverable_via_reset: false,
                requires_reconciliation: true,
            });
        }

        Ok(())
    }
}

/// Enforces `SAP-H1` session ownership and quarantine rules:
/// attached user models start inspection/preview-only; mutating, solve, and extraction
/// paths require an owned isolated session by default.
pub fn enforce_session_ownership_policy(
    identity: &Sap2000SessionIdentity,
    action: Sap2000SessionAction,
) -> Result<(), Sap2000HostFailure> {
    if identity.quarantined {
        return Err(Sap2000HostFailure {
            kind: Sap2000HostFailureKind::SessionQuarantined,
            code: "SAP2000_SESSION_QUARANTINED".to_string(),
            message: format!(
                "Session '{}' (PID {}) is quarantined: {}",
                identity.session_id,
                identity.process_id,
                identity
                    .quarantine_reason
                    .as_deref()
                    .unwrap_or("unverified transient state restoration")
            ),
            recoverable_via_reset: true,
            requires_reconciliation: false,
        });
    }

    if identity.ownership == Sap2000SessionOwnershipMode::AttachedReadOnly {
        match action {
            Sap2000SessionAction::InspectReadOnly | Sap2000SessionAction::Preview => Ok(()),
            Sap2000SessionAction::MutateModel
            | Sap2000SessionAction::RunSolve
            | Sap2000SessionAction::ExtractResults => Err(Sap2000HostFailure {
                kind: Sap2000HostFailureKind::OwnershipViolation,
                code: "SAP2000_OWNED_SESSION_REQUIRED".to_string(),
                message: format!(
                    "Action {:?} is forbidden on AttachedReadOnly session '{}' (PID {}); use an OwnedIsolated copy.",
                    action, identity.session_id, identity.process_id
                ),
                recoverable_via_reset: false,
                requires_reconciliation: false,
            }),
        }
    } else {
        Ok(())
    }
}

/// Disambiguates running SAP2000 instances by PID and/or normalized model file identity.
/// Rejects stale, missing, or ambiguous multi-instance matches.
pub fn disambiguate_sessions<'a>(
    sessions: &'a [Sap2000SessionIdentity],
    target_pid: Option<u32>,
    target_model_file: Option<&str>,
) -> Result<&'a Sap2000SessionIdentity, Sap2000HostFailure> {
    let matches: Vec<&Sap2000SessionIdentity> = sessions
        .iter()
        .filter(|s| target_pid.is_none_or(|pid| s.process_id == pid))
        .filter(|s| {
            target_model_file.is_none_or(|path| s.model_file.eq_ignore_ascii_case(path.trim()))
        })
        .collect();

    match matches.len() {
        1 => Ok(matches[0]),
        0 => Err(Sap2000HostFailure {
            kind: Sap2000HostFailureKind::StaleOrDuplicateInstance,
            code: "SAP2000_INSTANCE_NOT_FOUND".to_string(),
            message: "No running SAP2000 session matched the requested PID and model identity."
                .to_string(),
            recoverable_via_reset: true,
            requires_reconciliation: false,
        }),
        n => Err(Sap2000HostFailure {
            kind: Sap2000HostFailureKind::StaleOrDuplicateInstance,
            code: "SAP2000_AMBIGUOUS_INSTANCE".to_string(),
            message: format!(
                "{n} SAP2000 instances matched; provide explicit PID and model_file to disambiguate."
            ),
            recoverable_via_reset: false,
            requires_reconciliation: false,
        }),
    }
}

/// Classifies raw COM/worker error codes and diagnostics into [`Sap2000HostFailure`].
pub fn classify_host_error(raw_code: &str, detail: &str) -> Sap2000HostFailure {
    let combined = format!("{raw_code} {detail}").to_ascii_lowercase();
    if combined.contains("progid")
        || combined.contains("not_installed")
        || combined.contains("regdb")
    {
        Sap2000HostFailure {
            kind: Sap2000HostFailureKind::MissingComRegistration,
            code: "SAP2000_MISSING_COM_REGISTRATION".to_string(),
            message: detail.to_string(),
            recoverable_via_reset: false,
            requires_reconciliation: false,
        }
    } else if combined.contains("license") || combined.contains("program_level") {
        Sap2000HostFailure {
            kind: Sap2000HostFailureKind::LicenseDenial,
            code: "SAP2000_LICENSE_DENIED".to_string(),
            message: detail.to_string(),
            recoverable_via_reset: false,
            requires_reconciliation: false,
        }
    } else if combined.contains("elevation")
        || combined.contains("uac")
        || combined.contains("access is denied")
    {
        Sap2000HostFailure {
            kind: Sap2000HostFailureKind::ElevationMismatch,
            code: "SAP2000_ELEVATION_MISMATCH".to_string(),
            message: detail.to_string(),
            recoverable_via_reset: false,
            requires_reconciliation: false,
        }
    } else if combined.contains("dialog") || combined.contains("modal_prompt") {
        Sap2000HostFailure {
            kind: Sap2000HostFailureKind::NativeDialogBlocking,
            code: "SAP2000_NATIVE_DIALOG_BLOCKING".to_string(),
            message: detail.to_string(),
            recoverable_via_reset: true,
            requires_reconciliation: true,
        }
    } else if combined.contains("timeout") || combined.contains("timed out") {
        Sap2000HostFailure {
            kind: Sap2000HostFailureKind::RequestTimeout,
            code: "SAP2000_REQUEST_TIMEOUT".to_string(),
            message: detail.to_string(),
            recoverable_via_reset: true,
            requires_reconciliation: true,
        }
    } else if combined.contains("crash")
        || combined.contains("rpc_e_disconnected")
        || combined.contains("exited")
    {
        Sap2000HostFailure {
            kind: Sap2000HostFailureKind::WorkerCrash,
            code: "SAP2000_WORKER_CRASH".to_string(),
            message: detail.to_string(),
            recoverable_via_reset: true,
            requires_reconciliation: true,
        }
    } else if combined.contains("unsupported") || combined.contains("incompatible") {
        Sap2000HostFailure {
            kind: Sap2000HostFailureKind::IncompatibleHost,
            code: "SAP2000_INCOMPATIBLE_HOST".to_string(),
            message: detail.to_string(),
            recoverable_via_reset: false,
            requires_reconciliation: false,
        }
    } else {
        Sap2000HostFailure {
            kind: Sap2000HostFailureKind::StaleOrDuplicateInstance,
            code: raw_code.to_string(),
            message: detail.to_string(),
            recoverable_via_reset: true,
            requires_reconciliation: false,
        }
    }
}
