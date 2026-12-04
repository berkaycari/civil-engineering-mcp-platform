//! Unified task preflight, actionable blocker handoffs, and resumable partial progress (`WF-08`).
//!
//! Evaluates whether an engineering task has complete source context, host/license readiness,
//! units, dependencies, and authorization, or emits a partial progress summary plus a compact
//! batched question request and resumable workflow token.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// Stable machine-readable blocker codes for WF-08.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum BlockerReasonCode {
    MissingXref,
    UnsupportedObject,
    UnknownUnits,
    MissingStructuralInput,
    UnavailableSapTier,
    HostNotInstalled,
    InterruptedApproval,
    StaleSourceRevision,
}

/// Actionable step telling the user or calling agent how to clear a blocker or pivot safely.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ActionableNextStep {
    pub code: BlockerReasonCode,
    pub action_type: String,
    pub required_field: String,
    pub suggested_route: String,
    pub prompt_tr: String,
    pub prompt_en: String,
}

/// Compact batch of missing engineering decisions / approval gates asked once rather than repeatedly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BatchedDecisionRequest {
    pub decision_id: String,
    pub missing_questions: Vec<ActionableNextStep>,
    pub approval_required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_scope_summary: Option<String>,
}

/// Explicit boundary between what is safely covered vs omitted in a partial or blocked run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PartialProgressSummary {
    pub covered_scope: Vec<String>,
    pub omitted_scope: Vec<String>,
    pub affected_object_count: usize,
    pub answer_completeness: String,
}

/// Resumable workflow continuation token preserving source fingerprint, revision, and decisions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ResumableWorkflowToken {
    pub schema_version: String,
    pub token_id: String,
    pub workflow_kind: String,
    pub source_path: String,
    pub source_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_revision: Option<String>,
    pub pending_decisions: Vec<String>,
    #[serde(default)]
    pub supplied_decisions: BTreeMap<String, serde_json::Value>,
    pub approved: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved_by: Option<String>,
    pub artifact_budget_bytes: usize,
}

/// Typed preflight evaluation request across CAD, SAP2000, and cross-app workflows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TaskPreflightRequest {
    pub workflow_kind: String,
    pub source_path: String,
    pub source_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_revision: Option<String>,
    pub intended_outcome: String,
    #[serde(default)]
    pub write_scope: bool,
    pub host_runtime: String,
    #[serde(default = "default_true")]
    pub host_installed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sap_tier: Option<String>,
    #[serde(default = "default_true")]
    pub sap_tier_available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declared_units: Option<String>,
    #[serde(default)]
    pub missing_xrefs: Vec<String>,
    #[serde(default)]
    pub unsupported_objects: Vec<String>,
    #[serde(default)]
    pub missing_structural_inputs: Vec<String>,
    #[serde(default)]
    pub approval_granted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_source_sha256: Option<String>,
    #[serde(default)]
    pub covered_items: Vec<String>,
    #[serde(default)]
    pub omitted_items: Vec<String>,
    #[serde(default = "default_budget_bytes")]
    pub artifact_budget_bytes: usize,
}

fn default_true() -> bool {
    true
}

fn default_budget_bytes() -> usize {
    4 * 1024 * 1024
}

/// Unified preflight outcome (`ready`, `partial_needs_input`, or `blocked`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TaskPreflightReport {
    pub schema_version: String,
    pub status: String,
    pub blockers: Vec<BlockerReasonCode>,
    pub next_steps: Vec<ActionableNextStep>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batched_decision_request: Option<BatchedDecisionRequest>,
    pub partial_progress: PartialProgressSummary,
    pub resume_token: ResumableWorkflowToken,
    pub bilingual_hint_tr: String,
    pub bilingual_hint_en: String,
}

fn compute_token_id(req: &TaskPreflightRequest) -> String {
    let mut hasher = Sha256::new();
    hasher.update(req.workflow_kind.as_bytes());
    hasher.update(b"|");
    hasher.update(req.source_path.as_bytes());
    hasher.update(b"|");
    hasher.update(req.source_sha256.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(16);
    for byte in &digest[..8] {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    format!("wf08-{hex}")
}

/// Evaluates workflow readiness, blockers, partial progress, and resumable state.
pub fn evaluate_task_preflight(req: &TaskPreflightRequest) -> TaskPreflightReport {
    let mut blockers = Vec::new();
    let mut next_steps = Vec::new();
    let mut omitted_scope = req.omitted_items.clone();
    let mut pending_decisions = Vec::new();

    if let Some(expected) = req.expected_source_sha256.as_ref() {
        if expected != &req.source_sha256 {
            blockers.push(BlockerReasonCode::StaleSourceRevision);
            pending_decisions.push("refresh_source_revision".to_string());
            next_steps.push(ActionableNextStep {
                code: BlockerReasonCode::StaleSourceRevision,
                action_type: "refresh_source".to_string(),
                required_field: "expected_source_sha256".to_string(),
                suggested_route: "Re-read the latest drawing/model revision before applying mutations.".to_string(),
                prompt_tr: "Kaynak dosya revizyonu değişmiş. Güncel revizyonu yeniden okuyup devam edelim mi?".to_string(),
                prompt_en: "Source revision hash changed. Reload the current revision before continuing?".to_string(),
            });
        }
    }

    if !req.host_installed {
        blockers.push(BlockerReasonCode::HostNotInstalled);
        pending_decisions.push("choose_verified_route".to_string());
        omitted_scope.push(format!("host_runtime:{}", req.host_runtime));
        next_steps.push(ActionableNextStep {
            code: BlockerReasonCode::HostNotInstalled,
            action_type: "switch_verified_route".to_string(),
            required_field: "host_runtime".to_string(),
            suggested_route: "Use Rust DXF read/check route or supply exported native report/file from a licensed host.".to_string(),
            prompt_tr: format!("'{}' kurulu değil. Doğrulanmış alternatif rotaya geçilsin mi veya dışa aktarılmış dosya mı sağlanacak?", req.host_runtime),
            prompt_en: format!("Host '{}' is not installed. Switch to a verified alternative route or provide an exported file?", req.host_runtime),
        });
    }

    if !req.sap_tier_available {
        let tier = req
            .sap_tier
            .clone()
            .unwrap_or_else(|| "requested_sap_tier".to_string());
        blockers.push(BlockerReasonCode::UnavailableSapTier);
        pending_decisions.push("confirm_sap_tier_or_benchmark".to_string());
        omitted_scope.push(format!("sap_tier:{tier}"));
        next_steps.push(ActionableNextStep {
            code: BlockerReasonCode::UnavailableSapTier,
            action_type: "provide_native_report".to_string(),
            required_field: "sap_tier".to_string(),
            suggested_route: "Select an available licensed SAP2000 tier/design code or supply a verified native export.".to_string(),
            prompt_tr: format!("İstenen SAP2000 lisans seviyesi/modülü ('{tier}') mevcut değil. Desteklenen lisans veya yerel rapor sağlansın mı?"),
            prompt_en: format!("Requested SAP2000 license tier/module ('{tier}') is unavailable. Switch to a supported license or provide a native report?"),
        });
    }

    if req
        .declared_units
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .is_empty()
    {
        blockers.push(BlockerReasonCode::UnknownUnits);
        pending_decisions.push("declared_units".to_string());
        omitted_scope.push("drawing_units_unresolved".to_string());
        next_steps.push(ActionableNextStep {
            code: BlockerReasonCode::UnknownUnits,
            action_type: "confirm_unit".to_string(),
            required_field: "declared_units".to_string(),
            suggested_route: "Supply explicit drawing units (mm, cm, m, ft, or in).".to_string(),
            prompt_tr: "Çizim birimi belirsiz (INSUNITS tanımsız). Lütfen birimi onaylayın (mm, cm veya m).".to_string(),
            prompt_en: "Drawing units are unknown. Confirm explicit units (mm, cm, or m).".to_string(),
        });
    }

    if !req.missing_xrefs.is_empty() {
        blockers.push(BlockerReasonCode::MissingXref);
        pending_decisions.push("attach_xrefs".to_string());
        for xref in &req.missing_xrefs {
            omitted_scope.push(format!("xref:{xref}"));
        }
        next_steps.push(ActionableNextStep {
            code: BlockerReasonCode::MissingXref,
            action_type: "attach_xref".to_string(),
            required_field: "attach_xrefs".to_string(),
            suggested_route: "Attach or repath missing XREF files inside the workspace, or confirm proceeding with host-only scope.".to_string(),
            prompt_tr: format!("Eksik XREF referansları bulundu ({}). Dosya yollarını bağlayın veya yalnızca ana çizim kapsamıyla devamı onaylayın.", req.missing_xrefs.join(", ")),
            prompt_en: format!("Missing XREFs detected ({}). Attach/repath them or confirm continuing with host-only scope.", req.missing_xrefs.join(", ")),
        });
    }

    if !req.unsupported_objects.is_empty() {
        blockers.push(BlockerReasonCode::UnsupportedObject);
        pending_decisions.push("acknowledge_unsupported_scope".to_string());
        for obj in &req.unsupported_objects {
            omitted_scope.push(format!("unsupported:{obj}"));
        }
        next_steps.push(ActionableNextStep {
            code: BlockerReasonCode::UnsupportedObject,
            action_type: "switch_verified_route".to_string(),
            required_field: "acknowledge_unsupported_scope".to_string(),
            suggested_route: "Proceed reading supported entities with named omissions, or open in authoring host / Object Enabler.".to_string(),
            prompt_tr: format!("Desteklenmeyen özel nesneler ({}) atlanarak desteklenen kapsamla devam edilsin mi?", req.unsupported_objects.join(", ")),
            prompt_en: format!("Proceed on supported geometry while explicitly omitting unsupported custom objects ({})?", req.unsupported_objects.join(", ")),
        });
    }

    if !req.missing_structural_inputs.is_empty() {
        blockers.push(BlockerReasonCode::MissingStructuralInput);
        pending_decisions.push("structural_inputs".to_string());
        for inp in &req.missing_structural_inputs {
            omitted_scope.push(format!("structural_input:{inp}"));
        }
        next_steps.push(ActionableNextStep {
            code: BlockerReasonCode::MissingStructuralInput,
            action_type: "supply_structural_input".to_string(),
            required_field: "structural_inputs".to_string(),
            suggested_route:
                "Provide missing section/material/story/load inputs in one compact batch."
                    .to_string(),
            prompt_tr: format!(
                "Analiz/tasarım için eksik mühendislik girdileri gerekiyor: {}.",
                req.missing_structural_inputs.join(", ")
            ),
            prompt_en: format!(
                "Missing structural engineering inputs required: {}.",
                req.missing_structural_inputs.join(", ")
            ),
        });
    }

    if req.write_scope && !req.approval_granted {
        blockers.push(BlockerReasonCode::InterruptedApproval);
        pending_decisions.push("approval_granted".to_string());
        next_steps.push(ActionableNextStep {
            code: BlockerReasonCode::InterruptedApproval,
            action_type: "grant_approval".to_string(),
            required_field: "approval_granted".to_string(),
            suggested_route: "Review exact target path, source revision SHA-256, and planned changes before granting approval.".to_string(),
            prompt_tr: format!("Yazma/değişiklik işlemi için açık mühendis onayı bekleniyor: '{}'.", req.source_path),
            prompt_en: format!("Explicit approval is required before mutating '{}'.", req.source_path),
        });
    }

    let token_id = compute_token_id(req);
    let has_hard_block = blockers.iter().any(|b| {
        matches!(
            b,
            BlockerReasonCode::StaleSourceRevision
                | BlockerReasonCode::HostNotInstalled
                | BlockerReasonCode::UnavailableSapTier
        )
    });

    let status = if blockers.is_empty() {
        "ready".to_string()
    } else if !req.covered_items.is_empty() && !has_hard_block {
        "partial_needs_input".to_string()
    } else if !req.covered_items.is_empty() {
        "partial_needs_input".to_string()
    } else {
        "blocked".to_string()
    };

    let answer_completeness = if blockers.is_empty() && omitted_scope.is_empty() {
        "exact".to_string()
    } else if !req.covered_items.is_empty() {
        "partial_with_omissions".to_string()
    } else {
        "blocked".to_string()
    };

    let batched_decision_request = if next_steps.is_empty() {
        None
    } else {
        Some(BatchedDecisionRequest {
            decision_id: format!("batch-{token_id}"),
            missing_questions: next_steps.clone(),
            approval_required: req.write_scope && !req.approval_granted,
            approval_scope_summary: req.write_scope.then(|| {
                format!(
                    "Target '{}' (sha256 {}), outcome '{}'",
                    req.source_path, req.source_sha256, req.intended_outcome
                )
            }),
        })
    };

    let bilingual_hint_tr = if blockers.is_empty() {
        format!(
            "Ön kontrol başarılı: '{}' için işlem devam edebilir.",
            req.intended_outcome
        )
    } else {
        format!(
            "Kısmi/engelli durum ({} kapsanan, {} atlanan/bekleyen): eksik kararları tek seferde vererek aynı işi sürdürebilirsiniz.",
            req.covered_items.len(),
            omitted_scope.len()
        )
    };
    let bilingual_hint_en = if blockers.is_empty() {
        format!("Preflight passed for '{}'.", req.intended_outcome)
    } else {
        format!(
            "Partial or blocked state ({} covered, {} omitted/pending): supply the batched inputs to resume this workflow.",
            req.covered_items.len(),
            omitted_scope.len()
        )
    };

    TaskPreflightReport {
        schema_version: "cemp.wf08.preflight.v1".to_string(),
        status,
        blockers,
        next_steps,
        batched_decision_request,
        partial_progress: PartialProgressSummary {
            covered_scope: req.covered_items.clone(),
            omitted_scope,
            affected_object_count: req.covered_items.len(),
            answer_completeness,
        },
        resume_token: ResumableWorkflowToken {
            schema_version: "cemp.wf08.resume_token.v1".to_string(),
            token_id,
            workflow_kind: req.workflow_kind.clone(),
            source_path: req.source_path.clone(),
            source_sha256: req.source_sha256.clone(),
            model_revision: req.model_revision.clone(),
            pending_decisions,
            supplied_decisions: BTreeMap::new(),
            approved: req.approval_granted,
            approved_by: None,
            artifact_budget_bytes: req.artifact_budget_bytes,
        },
        bilingual_hint_tr,
        bilingual_hint_en,
    }
}

/// Resumes a paused WF-08 workflow with user-supplied decisions and optional approval.
pub fn resume_workflow_with_decisions(
    base_req: &TaskPreflightRequest,
    token: &ResumableWorkflowToken,
    decisions: &BTreeMap<String, serde_json::Value>,
    approve: bool,
    approver: Option<&str>,
) -> Result<TaskPreflightReport, String> {
    if token.source_sha256 != base_req.source_sha256 {
        return Err(format!(
            "Stale resume token: expected source_sha256 '{}' but current source is '{}'.",
            token.source_sha256, base_req.source_sha256
        ));
    }

    let mut updated = base_req.clone();
    if let Some(u) = decisions.get("declared_units").and_then(|v| v.as_str()) {
        updated.declared_units = Some(u.to_string());
    }
    if decisions
        .get("attach_xrefs")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
        || decisions
            .get("attach_xrefs")
            .and_then(|v| v.as_array())
            .is_some()
    {
        updated.missing_xrefs.clear();
    }
    if decisions
        .get("acknowledge_unsupported_scope")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        updated.unsupported_objects.clear();
    }
    if decisions.get("structural_inputs").is_some() {
        updated.missing_structural_inputs.clear();
    }
    if decisions.get("sap_tier").and_then(|v| v.as_str()).is_some() {
        updated.sap_tier_available = true;
    }
    if decisions
        .get("choose_verified_route")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        updated.host_installed = true;
    }
    if decisions
        .get("refresh_source_revision")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        updated.expected_source_sha256 = Some(updated.source_sha256.clone());
    }
    if approve {
        updated.approval_granted = true;
    }

    let mut report = evaluate_task_preflight(&updated);
    let mut merged = token.supplied_decisions.clone();
    for (k, v) in decisions {
        merged.insert(k.clone(), v.clone());
    }
    report.resume_token.supplied_decisions = merged;
    report.resume_token.approved = updated.approval_granted;
    report.resume_token.approved_by = approver.map(|s| s.to_string());
    Ok(report)
}
