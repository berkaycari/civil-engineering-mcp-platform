//! # Structural Solver Lifecycle & Diagnostics
//!
//! Vendor-neutral solver execution lifecycle states, transition validation,
//! structured diagnostics, and event logging for structural finite-element solvers.
//! Used across Dlubal RFEM 6, CSI SAP2000, and other structural adapters.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Comprehensive solver execution lifecycle states for structural finite-element solvers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SolverLifecycleState {
    /// Initial unstarted state before submission.
    NotStarted,
    /// Preflight validation of model identity, license, and solver readiness.
    Preflight,
    /// Solver run submitted to backend worker or application process.
    Submitted,
    /// Solver actively executing calculation.
    Running,
    /// Solver completed successfully with results confirmed available.
    Completed,
    /// Solver failed with numerical, instability, or configuration error.
    Failed,
    /// Solver run timed out; execution state is uncertain.
    TimedOut,
    /// Solver run cancelled by operator or supervisory process.
    Cancelled,
    /// Connection to solver lost during calculation.
    ConnectionLost,
    /// Solver reported success, but results were unavailable or empty.
    ResultsUnavailable,
    /// Post-failure or timeout state requiring reconciliation before subsequent actions.
    ReconciliationRequired,
}

impl SolverLifecycleState {
    /// Checks if a transition from `self` to `target` is valid according to the lifecycle state machine.
    pub fn can_transition_to(&self, target: SolverLifecycleState) -> bool {
        use SolverLifecycleState::*;
        matches!(
            (self, target),
            (NotStarted, Preflight)
                | (Preflight, Submitted)
                | (Preflight, Failed)
                | (Preflight, Cancelled)
                | (Submitted, Running)
                | (Submitted, Failed)
                | (Submitted, TimedOut)
                | (Submitted, ConnectionLost)
                | (Submitted, Cancelled)
                | (Running, Completed)
                | (Running, Failed)
                | (Running, TimedOut)
                | (Running, ConnectionLost)
                | (Running, ResultsUnavailable)
                | (Running, Cancelled)
                | (TimedOut, ReconciliationRequired)
                | (ConnectionLost, ReconciliationRequired)
                | (ResultsUnavailable, ReconciliationRequired)
                | (Failed, ReconciliationRequired)
                | (ReconciliationRequired, Preflight)
                | (ReconciliationRequired, NotStarted)
                | (Cancelled, NotStarted)
        )
    }

    /// True if this state is terminal (execution finished; non-recoverable without a new analysis request).
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Failed | Self::Cancelled | Self::ResultsUnavailable
        )
    }

    /// True if this state requires reconciliation before another calculation can begin.
    pub fn requires_reconciliation(&self) -> bool {
        matches!(
            self,
            Self::TimedOut | Self::ConnectionLost | Self::ReconciliationRequired
        )
    }
}

/// Error raised when an invalid solver state transition is attempted.
#[derive(Debug, Clone, PartialEq, Eq, Error, Serialize, Deserialize, JsonSchema)]
#[error("Invalid solver state transition from {from:?} to {to:?}: {reason}")]
pub struct SolverTransitionError {
    pub from: SolverLifecycleState,
    pub to: SolverLifecycleState,
    pub reason: String,
}

/// Structured diagnostic error codes emitted by structural solvers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SolverDiagnosticCode {
    /// Zero pivot or singularity encountered during stiffness matrix factorization.
    NumericalSingularity,
    /// Mechanism or unconstrained rigid-body motion detected.
    GeometricInstability,
    /// Non-linear analysis reached maximum iterations without convergence.
    NonConvergence,
    /// Boundary conditions or support constraints invalid or conflicting.
    InvalidBoundaryCondition,
    /// FE mesh generation failed or produced invalid element geometries.
    MeshGenerationFailed,
    /// License or API quota depleted.
    LicenseOrQuotaExhausted,
    /// Target structural model not found on solver host.
    ModelNotFound,
    /// Calculation exceeded allotted time budget.
    TimeoutExceeded,
    /// Calculation claimed success, but results were missing or incomplete.
    ResultsNotAvailable,
    /// Unspecified internal solver crash or exception.
    InternalSolverError,
}

/// Diagnostic severity classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticSeverity {
    Warning,
    Error,
    Fatal,
}

/// Structured diagnostic finding emitted during solver preflight, execution, or post-processing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SolverDiagnostic {
    pub code: SolverDiagnosticCode,
    pub severity: DiagnosticSeverity,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entity_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dof_index: Option<u32>,
}

impl SolverDiagnostic {
    pub fn error(code: SolverDiagnosticCode, message: impl Into<String>) -> Self {
        Self {
            code,
            severity: DiagnosticSeverity::Error,
            message: message.into(),
            entity_type: None,
            entity_id: None,
            dof_index: None,
        }
    }

    pub fn fatal(code: SolverDiagnosticCode, message: impl Into<String>) -> Self {
        Self {
            code,
            severity: DiagnosticSeverity::Fatal,
            message: message.into(),
            entity_type: None,
            entity_id: None,
            dof_index: None,
        }
    }

    pub fn warning(code: SolverDiagnosticCode, message: impl Into<String>) -> Self {
        Self {
            code,
            severity: DiagnosticSeverity::Warning,
            message: message.into(),
            entity_type: None,
            entity_id: None,
            dof_index: None,
        }
    }

    pub fn with_entity(mut self, entity_type: impl Into<String>, entity_id: u32) -> Self {
        self.entity_type = Some(entity_type.into());
        self.entity_id = Some(entity_id);
        self
    }

    pub fn with_dof(mut self, dof_index: u32) -> Self {
        self.dof_index = Some(dof_index);
        self
    }
}

/// Recorded audit event capturing state transitions during solver execution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SolverLifecycleEvent {
    pub from_state: SolverLifecycleState,
    pub to_state: SolverLifecycleState,
    pub timestamp_epoch_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// Stateful solver lifecycle manager validating transitions and logging audit events.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SolverLifecycleStateMachine {
    current_state: SolverLifecycleState,
    history: Vec<SolverLifecycleEvent>,
}

impl Default for SolverLifecycleStateMachine {
    fn default() -> Self {
        Self::new()
    }
}

impl SolverLifecycleStateMachine {
    pub fn new() -> Self {
        Self {
            current_state: SolverLifecycleState::NotStarted,
            history: Vec::new(),
        }
    }

    pub fn with_initial_state(state: SolverLifecycleState) -> Self {
        Self {
            current_state: state,
            history: Vec::new(),
        }
    }

    pub fn current_state(&self) -> SolverLifecycleState {
        self.current_state
    }

    pub fn history(&self) -> &[SolverLifecycleEvent] {
        &self.history
    }

    pub fn is_terminal(&self) -> bool {
        self.current_state.is_terminal()
    }

    pub fn requires_reconciliation(&self) -> bool {
        self.current_state.requires_reconciliation()
    }

    /// Attempts to transition the state machine to `target`, recording an audit event on success.
    pub fn transition_to(
        &mut self,
        target: SolverLifecycleState,
        timestamp_epoch_ms: u64,
        message: Option<String>,
    ) -> Result<(), SolverTransitionError> {
        if !self.current_state.can_transition_to(target) {
            return Err(SolverTransitionError {
                from: self.current_state,
                to: target,
                reason: format!(
                    "Transition from {:?} to {:?} violates solver lifecycle invariants",
                    self.current_state, target
                ),
            });
        }

        let event = SolverLifecycleEvent {
            from_state: self.current_state,
            to_state: target,
            timestamp_epoch_ms,
            message,
        };
        self.history.push(event);
        self.current_state = target;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_valid_solver_lifecycle_progression() {
        let mut sm = SolverLifecycleStateMachine::new();
        assert_eq!(sm.current_state(), SolverLifecycleState::NotStarted);
        assert!(!sm.is_terminal());

        sm.transition_to(
            SolverLifecycleState::Preflight,
            1000,
            Some("Preflight check".into()),
        )
        .expect("preflight");
        assert_eq!(sm.current_state(), SolverLifecycleState::Preflight);

        sm.transition_to(
            SolverLifecycleState::Submitted,
            2000,
            Some("Submitted to RFEM worker".into()),
        )
        .expect("submitted");
        assert_eq!(sm.current_state(), SolverLifecycleState::Submitted);

        sm.transition_to(
            SolverLifecycleState::Running,
            3000,
            Some("Calculation running".into()),
        )
        .expect("running");
        assert_eq!(sm.current_state(), SolverLifecycleState::Running);

        sm.transition_to(
            SolverLifecycleState::Completed,
            4000,
            Some("Results verified".into()),
        )
        .expect("completed");
        assert_eq!(sm.current_state(), SolverLifecycleState::Completed);
        assert!(sm.is_terminal());
        assert_eq!(sm.history().len(), 4);
    }

    #[test]
    fn test_invalid_solver_state_transition_rejected() {
        let mut sm = SolverLifecycleStateMachine::new();
        // Cannot jump directly from NotStarted to Completed
        let err = sm
            .transition_to(SolverLifecycleState::Completed, 1000, None)
            .unwrap_err();
        assert_eq!(err.from, SolverLifecycleState::NotStarted);
        assert_eq!(err.to, SolverLifecycleState::Completed);

        // Advance to Completed
        sm.transition_to(SolverLifecycleState::Preflight, 1000, None)
            .unwrap();
        sm.transition_to(SolverLifecycleState::Submitted, 2000, None)
            .unwrap();
        sm.transition_to(SolverLifecycleState::Running, 3000, None)
            .unwrap();
        sm.transition_to(SolverLifecycleState::Completed, 4000, None)
            .unwrap();

        // Completed cannot transition back to Running
        let err2 = sm
            .transition_to(SolverLifecycleState::Running, 5000, None)
            .unwrap_err();
        assert_eq!(err2.from, SolverLifecycleState::Completed);
        assert_eq!(err2.to, SolverLifecycleState::Running);
    }

    #[test]
    fn test_timeout_requires_reconciliation() {
        let mut sm = SolverLifecycleStateMachine::new();
        sm.transition_to(SolverLifecycleState::Preflight, 1000, None)
            .unwrap();
        sm.transition_to(SolverLifecycleState::Submitted, 2000, None)
            .unwrap();
        sm.transition_to(SolverLifecycleState::Running, 3000, None)
            .unwrap();
        sm.transition_to(
            SolverLifecycleState::TimedOut,
            4000,
            Some("gRPC deadline exceeded".into()),
        )
        .unwrap();

        assert_eq!(sm.current_state(), SolverLifecycleState::TimedOut);
        assert!(sm.requires_reconciliation());

        sm.transition_to(
            SolverLifecycleState::ReconciliationRequired,
            5000,
            Some("Checking has_results".into()),
        )
        .unwrap();
        assert_eq!(
            sm.current_state(),
            SolverLifecycleState::ReconciliationRequired
        );
        assert!(sm.requires_reconciliation());

        sm.transition_to(
            SolverLifecycleState::Preflight,
            6000,
            Some("Reconciled; re-starting".into()),
        )
        .unwrap();
        assert!(!sm.requires_reconciliation());
    }

    #[test]
    fn test_solver_diagnostic_builder() {
        let diag = SolverDiagnostic::fatal(
            SolverDiagnosticCode::NumericalSingularity,
            "Zero pivot encountered at DOF phi_Z",
        )
        .with_entity("Node", 3)
        .with_dof(6);

        assert_eq!(diag.code, SolverDiagnosticCode::NumericalSingularity);
        assert_eq!(diag.severity, DiagnosticSeverity::Fatal);
        assert_eq!(diag.entity_type, Some("Node".to_string()));
        assert_eq!(diag.entity_id, Some(3));
        assert_eq!(diag.dof_index, Some(6));
    }
}
