//! P6-H10 Financial Period Calendars, Immutable Close/Reopen Audit Events,
//! Posting Batches, and Stored Period vs Lifetime Actual Reconciliation.

use crate::cost::{CostError, CurrencyCode, ExactDecimal};
use crate::ids::{ActivityId, ProjectId, ResourceAssignmentId};
use crate::time::CalendarDate;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// Lifecycle state of an accounting/project-controls financial period.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum FinancialPeriodStatus {
    Open,
    Closed,
    Reopened,
}

/// Explicit financial period definition aligned with Primavera P6 `FINDATES`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FinancialPeriod {
    pub period_id: String,
    pub name: String,
    pub start_date: CalendarDate,
    pub end_date: CalendarDate,
    pub status: FinancialPeriodStatus,
}

/// Kind of immutable lifecycle/posting audit event stored in [`FinancialPeriodLedger`].
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum FinancialPeriodAuditAction {
    Closed,
    Reopened,
    PostedBatch,
}

/// Append-only audit entry recording financial period closes, reopens, and posting batches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FinancialPeriodAuditEvent {
    pub sequence: u64,
    pub action: FinancialPeriodAuditAction,
    pub period_id: String,
    pub actor: String,
    pub authority_note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_date_label: Option<String>,
    pub timestamp_utc: String,
}

/// Single posted period-performance record bound to an activity (and optional resource assignment).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FinancialPeriodPostingEntry {
    pub activity_id: ActivityId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_assignment_id: Option<ResourceAssignmentId>,
    pub period_actual_cost: ExactDecimal,
    pub currency: CurrencyCode,
}

/// Approved posting batch tying stored period performance to exact project, baseline, and data date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FinancialPeriodPostingBatch {
    pub batch_id: String,
    pub project_id: ProjectId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_baseline_id: Option<String>,
    pub schedule_data_date_label: String,
    pub period_id: String,
    pub actor: String,
    pub authority_note: String,
    pub timestamp_utc: String,
    pub entries: Vec<FinancialPeriodPostingEntry>,
    pub batch_sha256: String,
}

impl FinancialPeriodPostingBatch {
    /// Computes and seals canonical SHA-256 over the batch payload.
    pub fn seal(mut self) -> Result<Self, FinancialPeriodError> {
        self.batch_sha256.clear();
        let bytes = serde_json::to_vec(&self)
            .map_err(|e| FinancialPeriodError::Serialization(e.to_string()))?;
        self.batch_sha256 = hex::encode(Sha256::digest(&bytes));
        Ok(self)
    }
}

/// Comparison reconciling cumulative stored period actuals + unposted current actuals against lifetime actuals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PeriodVsLifetimeReconciliation {
    pub project_id: ProjectId,
    pub stored_period_totals_by_currency: BTreeMap<CurrencyCode, ExactDecimal>,
    pub current_period_totals_by_currency: BTreeMap<CurrencyCode, ExactDecimal>,
    pub combined_totals_by_currency: BTreeMap<CurrencyCode, ExactDecimal>,
    pub expected_lifetime_by_currency: BTreeMap<CurrencyCode, ExactDecimal>,
    pub matches_expected_lifetime: bool,
}

/// Stateful ledger managing financial periods, close/reopen events, posting batches, and deduplication.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FinancialPeriodLedger {
    pub project_id: ProjectId,
    pub periods: BTreeMap<String, FinancialPeriod>,
    pub posted_batches: Vec<FinancialPeriodPostingBatch>,
    pub audit_events: Vec<FinancialPeriodAuditEvent>,
}

impl FinancialPeriodLedger {
    pub fn new(project_id: ProjectId, periods: Vec<FinancialPeriod>) -> Self {
        let map = periods
            .into_iter()
            .map(|p| (p.period_id.clone(), p))
            .collect();
        Self {
            project_id,
            periods: map,
            posted_batches: Vec::new(),
            audit_events: Vec::new(),
        }
    }

    pub fn close_period(
        &mut self,
        period_id: &str,
        actor: &str,
        note: &str,
        timestamp_utc: &str,
    ) -> Result<(), FinancialPeriodError> {
        let p = self
            .periods
            .get_mut(period_id)
            .ok_or_else(|| FinancialPeriodError::UnknownPeriod(period_id.to_string()))?;
        if p.status == FinancialPeriodStatus::Closed {
            return Err(FinancialPeriodError::PeriodAlreadyClosed(
                period_id.to_string(),
            ));
        }
        p.status = FinancialPeriodStatus::Closed;
        let seq = (self.audit_events.len() as u64) + 1;
        self.audit_events.push(FinancialPeriodAuditEvent {
            sequence: seq,
            action: FinancialPeriodAuditAction::Closed,
            period_id: period_id.to_string(),
            actor: actor.to_string(),
            authority_note: note.to_string(),
            baseline_id: None,
            data_date_label: None,
            timestamp_utc: timestamp_utc.to_string(),
        });
        Ok(())
    }

    pub fn reopen_period(
        &mut self,
        period_id: &str,
        actor: &str,
        reason: &str,
        timestamp_utc: &str,
    ) -> Result<(), FinancialPeriodError> {
        let p = self
            .periods
            .get_mut(period_id)
            .ok_or_else(|| FinancialPeriodError::UnknownPeriod(period_id.to_string()))?;
        if p.status != FinancialPeriodStatus::Closed {
            return Err(FinancialPeriodError::PeriodNotClosed(period_id.to_string()));
        }
        p.status = FinancialPeriodStatus::Reopened;
        let seq = (self.audit_events.len() as u64) + 1;
        self.audit_events.push(FinancialPeriodAuditEvent {
            sequence: seq,
            action: FinancialPeriodAuditAction::Reopened,
            period_id: period_id.to_string(),
            actor: actor.to_string(),
            authority_note: reason.to_string(),
            baseline_id: None,
            data_date_label: None,
            timestamp_utc: timestamp_utc.to_string(),
        });
        Ok(())
    }

    /// Posts an approved financial-period batch while rejecting duplicate batch IDs,
    /// duplicate `(period_id, activity_id, assignment_id)` actuals, and closed periods.
    pub fn post_batch(
        &mut self,
        batch: FinancialPeriodPostingBatch,
    ) -> Result<(), FinancialPeriodError> {
        if batch.project_id != self.project_id {
            return Err(FinancialPeriodError::ProjectMismatch {
                expected: self.project_id.to_string(),
                actual: batch.project_id.to_string(),
            });
        }
        let period = self
            .periods
            .get(&batch.period_id)
            .ok_or_else(|| FinancialPeriodError::UnknownPeriod(batch.period_id.clone()))?;
        if period.status == FinancialPeriodStatus::Closed {
            return Err(FinancialPeriodError::PostingToClosedPeriod(
                batch.period_id.clone(),
            ));
        }
        if self
            .posted_batches
            .iter()
            .any(|b| b.batch_id == batch.batch_id)
        {
            return Err(FinancialPeriodError::DuplicateBatch(batch.batch_id));
        }

        // Prevent duplicate posting of the same `(period_id, activity_id, resource_assignment_id)` slot
        let mut seen_slots: BTreeSet<(String, ActivityId, Option<ResourceAssignmentId>)> =
            BTreeSet::new();
        for existing in &self.posted_batches {
            for e in &existing.entries {
                seen_slots.insert((
                    existing.period_id.clone(),
                    e.activity_id.clone(),
                    e.resource_assignment_id.clone(),
                ));
            }
        }
        for e in &batch.entries {
            let slot = (
                batch.period_id.clone(),
                e.activity_id.clone(),
                e.resource_assignment_id.clone(),
            );
            if !seen_slots.insert(slot) {
                return Err(FinancialPeriodError::DuplicatePeriodActuals {
                    period_id: batch.period_id,
                    activity_id: e.activity_id.to_string(),
                });
            }
        }

        let seq = (self.audit_events.len() as u64) + 1;
        self.audit_events.push(FinancialPeriodAuditEvent {
            sequence: seq,
            action: FinancialPeriodAuditAction::PostedBatch,
            period_id: batch.period_id.clone(),
            actor: batch.actor.clone(),
            authority_note: batch.authority_note.clone(),
            baseline_id: batch.active_baseline_id.clone(),
            data_date_label: Some(batch.schedule_data_date_label.clone()),
            timestamp_utc: batch.timestamp_utc.clone(),
        });
        self.posted_batches.push(batch);
        Ok(())
    }

    /// Reconciles stored financial periods + unposted current period actuals against expected lifetime actuals.
    pub fn reconcile_period_vs_lifetime_actuals(
        &self,
        current_period_totals_by_currency: &BTreeMap<CurrencyCode, ExactDecimal>,
        expected_lifetime_by_currency: &BTreeMap<CurrencyCode, ExactDecimal>,
    ) -> Result<PeriodVsLifetimeReconciliation, FinancialPeriodError> {
        let mut stored_period_totals_by_currency: BTreeMap<CurrencyCode, ExactDecimal> =
            BTreeMap::new();
        for b in &self.posted_batches {
            for e in &b.entries {
                let entry = stored_period_totals_by_currency
                    .entry(e.currency.clone())
                    .or_insert(ExactDecimal::ZERO);
                *entry = entry.checked_add(e.period_actual_cost)?;
            }
        }

        let mut all_curr: BTreeSet<CurrencyCode> = BTreeSet::new();
        all_curr.extend(stored_period_totals_by_currency.keys().cloned());
        all_curr.extend(current_period_totals_by_currency.keys().cloned());
        all_curr.extend(expected_lifetime_by_currency.keys().cloned());

        let mut combined_totals_by_currency = BTreeMap::new();
        let mut matches_expected_lifetime = true;
        for curr in all_curr {
            let stored = stored_period_totals_by_currency
                .get(&curr)
                .copied()
                .unwrap_or(ExactDecimal::ZERO);
            let current = current_period_totals_by_currency
                .get(&curr)
                .copied()
                .unwrap_or(ExactDecimal::ZERO);
            let comb = stored.checked_add(current)?;
            let exp = expected_lifetime_by_currency
                .get(&curr)
                .copied()
                .unwrap_or(ExactDecimal::ZERO);
            if comb != exp {
                matches_expected_lifetime = false;
            }
            combined_totals_by_currency.insert(curr, comb);
        }

        Ok(PeriodVsLifetimeReconciliation {
            project_id: self.project_id.clone(),
            stored_period_totals_by_currency,
            current_period_totals_by_currency: current_period_totals_by_currency.clone(),
            combined_totals_by_currency,
            expected_lifetime_by_currency: expected_lifetime_by_currency.clone(),
            matches_expected_lifetime,
        })
    }
}

/// Errors emitted by financial-period governance and batch posting.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum FinancialPeriodError {
    #[error(transparent)]
    Cost(#[from] CostError),
    #[error("Unknown financial period '{0}'")]
    UnknownPeriod(String),
    #[error("Financial period '{0}' is already closed")]
    PeriodAlreadyClosed(String),
    #[error("Financial period '{0}' is not closed and cannot be reopened")]
    PeriodNotClosed(String),
    #[error("Cannot post batch into closed financial period '{0}'")]
    PostingToClosedPeriod(String),
    #[error("Duplicate financial period batch '{0}' rejected to prevent duplicate actuals")]
    DuplicateBatch(String),
    #[error("Duplicate period actuals for period '{period_id}', activity '{activity_id}'")]
    DuplicatePeriodActuals {
        period_id: String,
        activity_id: String,
    },
    #[error("Batch project '{actual}' does not match ledger project '{expected}'")]
    ProjectMismatch { expected: String, actual: String },
    #[error("Serialization error: {0}")]
    Serialization(String),
}
