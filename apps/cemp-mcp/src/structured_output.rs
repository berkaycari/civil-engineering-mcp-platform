//! MCP `outputSchema` and validated `structuredContent` envelopes for critical workflows.
//!
//! Ensures every critical engineering workflow tool advertises a deterministic JSON output schema
//! in `tools/list` / `cemp_capability_describe` and emits schema-validated `structuredContent`
//! alongside backward-compatible plain-text `content`.

use schemars::{schema_for, JsonSchema};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;

pub const MCP_TOOL_RESULT_SCHEMA_VERSION: &str = "cemp.mcp.tool_result.v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ToolOutcomeStatus {
    Ok,
    Error,
    Blocked,
    Cancelled,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuredVerificationEvidence {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification_level: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_bundle_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest_all_valid: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StructuredProgressInfo {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<Value>,
    #[serde(default)]
    pub cancellation_acknowledged: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CriticalWorkflowEnvelope {
    pub schema_version: String,
    pub tool_name: String,
    pub status: ToolOutcomeStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification: Option<StructuredVerificationEvidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<StructuredProgressInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
}

pub fn is_critical_workflow_tool(tool_name: &str) -> bool {
    matches!(
        tool_name,
        "cemp_project_init"
            | "cemp_manifest_verify"
            | "cemp_dxf_mutation_preview"
            | "cemp_dxf_mutation_apply"
            | "cemp_dxf_quantity_export"
            | "cemp_excel_patch_preview"
            | "cemp_excel_patch_apply"
            | "cemp_structural_verify"
            | "cemp_sap2000_reset"
            | "cemp_sap2000_model_preview"
            | "cemp_sap2000_model_apply"
            | "cemp_sap2000_analysis_preview"
            | "cemp_sap2000_analysis_run"
            | "cemp_sap2000_analysis_reconcile"
            | "cemp_sap2000_results_extract"
            | "cemp_sap2000_analysis_provenance"
            | "cemp_schedule_primavera_export"
            | "cemp_dask_convert_extended"
            | "cemp_dask_cross_artifact_verify"
            | "cemp_m11_workflow_preview"
            | "cemp_m11_workflow_apply"
            | "cemp_m11_workflow_verify"
            | "cemp_m11_project_controls_preview"
            | "cemp_m11_project_controls_apply"
    ) || tool_name.starts_with("cemp_autocad_")
        || tool_name.starts_with("cemp_rfem_")
}

pub fn output_schema_for_tool(tool_name: &str) -> Option<Value> {
    if !is_critical_workflow_tool(tool_name) {
        return None;
    }
    let root = schema_for!(CriticalWorkflowEnvelope);
    serde_json::to_value(root).ok()
}

pub fn infer_error_code(text: &str) -> String {
    let trimmed = text.trim();
    for known in [
        "RECONCILIATION_REQUIRED",
        "ERR_PERMISSION_DENIED",
        "ERR_APPROVAL_REQUIRED",
        "SAP2000_SOLVE_UNVERIFIED",
        "SAP2000_SDB_HASH_MISMATCH",
        "SAP2000_MODEL_NOT_LOCKED_AFTER_SOLVE",
        "SAP2000_UNIT_MISMATCH",
        "SAP2000_CASE_BINDING_MISMATCH",
        "SAP2000_COMBO_BINDING_MISMATCH",
        "REVISION_MISMATCH",
        "PROJECT_MISMATCH",
        "STALE_ARTIFACT",
        "READBACK_MISMATCH",
        "READBACK_INSPECT_FAILED",
        "APPROVAL_REQUIRED",
        "CANCELLED",
        "BLOCKED",
    ] {
        if trimmed.contains(known) {
            return known.to_string();
        }
    }
    if let Some((prefix, _)) = trimmed.split_once(':') {
        let code = prefix
            .trim()
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect::<String>();
        if !code.is_empty() && code.len() <= 64 {
            return code;
        }
    }
    "WORKFLOW_ERROR".to_string()
}

fn collect_string_array(obj: &serde_json::Map<String, Value>, key: &str, out: &mut Vec<String>) {
    if let Some(arr) = obj.get(key).and_then(Value::as_array) {
        for item in arr {
            if let Some(s) = item.as_str() {
                if !s.trim().is_empty() && !out.iter().any(|w| w == s) {
                    out.push(s.to_string());
                }
            }
        }
    }
}

pub fn build_and_validate_structured_content(
    tool_name: &str,
    parsed_result: Option<&Value>,
    raw_text: &str,
    is_error: bool,
) -> Result<Value, String> {
    let obj = parsed_result.and_then(Value::as_object);

    let cancellation_ack = obj
        .and_then(|m| {
            m.get("cancellation_acknowledged")
                .or_else(|| {
                    m.get("progress")
                        .and_then(|p| p.get("cancellation_acknowledged"))
                })
                .and_then(Value::as_bool)
        })
        .unwrap_or(false)
        || raw_text.contains("CANCELLED");

    let status = if is_error {
        if cancellation_ack {
            ToolOutcomeStatus::Cancelled
        } else if raw_text.contains("BLOCKED") || raw_text.contains("RECONCILIATION_REQUIRED") {
            ToolOutcomeStatus::Blocked
        } else {
            ToolOutcomeStatus::Error
        }
    } else if cancellation_ack {
        ToolOutcomeStatus::Cancelled
    } else if obj
        .and_then(|m| m.get("status").and_then(Value::as_str))
        .is_some_and(|s| s.eq_ignore_ascii_case("blocked"))
    {
        ToolOutcomeStatus::Blocked
    } else {
        ToolOutcomeStatus::Ok
    };

    let error_code = if matches!(status, ToolOutcomeStatus::Ok) {
        obj.and_then(|m| m.get("error_code").and_then(Value::as_str))
            .map(ToString::to_string)
    } else {
        obj.and_then(|m| m.get("error_code").and_then(Value::as_str))
            .map(ToString::to_string)
            .or_else(|| Some(infer_error_code(raw_text)))
    };

    let operation_id = obj.and_then(|m| {
        for k in [
            "operation_id",
            "solver_run_id",
            "worker_operation_id",
            "analysis_id",
            "analysis_plan_hash",
            "plan_hash",
        ] {
            if let Some(s) = m.get(k).and_then(Value::as_str) {
                return Some(s.to_string());
            }
        }
        m.get("solver_execution_evidence")
            .and_then(|v| v.get("solver_run_id"))
            .and_then(Value::as_str)
            .map(ToString::to_string)
    });

    let mut warnings = Vec::new();
    if let Some(m) = obj {
        collect_string_array(m, "warnings", &mut warnings);
        collect_string_array(m, "worker_warnings", &mut warnings);
        if let Some(arr) = m.get("omitted_sections").and_then(Value::as_array) {
            if !arr.is_empty() {
                warnings.push(format!("omitted_sections={}", json!(arr)));
            }
        }
    }

    let verification = obj.map(|m| StructuredVerificationEvidence {
        verification_level: m
            .get("verification_level")
            .and_then(Value::as_str)
            .map(ToString::to_string),
        project_id: m
            .get("project_id")
            .or_else(|| {
                m.get("extraction_binding")
                    .and_then(|b| b.get("project_id"))
            })
            .and_then(Value::as_str)
            .map(ToString::to_string),
        project_revision: m
            .get("project_revision")
            .or_else(|| {
                m.get("extraction_binding")
                    .and_then(|b| b.get("project_revision"))
            })
            .and_then(Value::as_u64),
        model_file: m
            .get("model_file")
            .and_then(Value::as_str)
            .map(ToString::to_string),
        artifact_sha256: m
            .get("sdb_sha256_after")
            .or_else(|| m.get("sdb_sha256"))
            .or_else(|| m.get("sha256"))
            .or_else(|| m.get("canonical_extended_model_sha256"))
            .and_then(Value::as_str)
            .map(ToString::to_string),
        result_bundle_sha256: m
            .get("result_bundle_sha256")
            .and_then(Value::as_str)
            .map(ToString::to_string),
        manifest_all_valid: m
            .get("is_all_valid")
            .or_else(|| m.get("manifest_all_valid"))
            .or_else(|| {
                m.get("verification_report")
                    .and_then(|v| v.get("all_valid"))
            })
            .and_then(Value::as_bool),
    });

    let progress = obj.and_then(|m| {
        let events = m
            .get("progress_events")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if !events.is_empty() || cancellation_ack {
            Some(StructuredProgressInfo {
                events,
                cancellation_acknowledged: cancellation_ack,
            })
        } else {
            None
        }
    });

    let envelope = CriticalWorkflowEnvelope {
        schema_version: MCP_TOOL_RESULT_SCHEMA_VERSION.to_string(),
        tool_name: tool_name.to_string(),
        status,
        error_code,
        operation_id,
        warnings,
        verification,
        progress,
        message: if is_error {
            Some(raw_text.to_string())
        } else {
            obj.and_then(|m| m.get("message").and_then(Value::as_str))
                .map(ToString::to_string)
        },
        result: parsed_result.cloned(),
    };

    let val = serde_json::to_value(&envelope)
        .map_err(|e| format!("Failed to serialize structuredContent: {e}"))?;
    validate_structured_envelope(&val)?;
    Ok(val)
}

pub fn validate_structured_envelope(val: &Value) -> Result<(), String> {
    let obj = val
        .as_object()
        .ok_or_else(|| "structuredContent must be a JSON object".to_string())?;
    for req in ["schema_version", "tool_name", "status"] {
        if obj
            .get(req)
            .and_then(Value::as_str)
            .is_none_or(str::is_empty)
        {
            return Err(format!("structuredContent missing required string '{req}'"));
        }
    }
    let parsed: CriticalWorkflowEnvelope = serde_json::from_value(val.clone())
        .map_err(|e| format!("structuredContent failed schema validation: {e}"))?;
    if !matches!(parsed.status, ToolOutcomeStatus::Ok)
        && parsed
            .error_code
            .as_deref()
            .is_none_or(|c| c.trim().is_empty())
    {
        return Err("non-ok structuredContent must provide non-empty error_code".to_string());
    }
    Ok(())
}

pub fn jsonrpc_id_key(id: &Value) -> Option<String> {
    if id.is_null() {
        return None;
    }
    Some(id.to_string())
}

pub fn extract_call_tool_names(req: &Value) -> HashMap<String, String> {
    let mut map = HashMap::new();
    match req {
        Value::Object(obj) => {
            if obj.get("method").and_then(Value::as_str) == Some("tools/call") {
                if let (Some(id), Some(name)) = (
                    obj.get("id").and_then(jsonrpc_id_key),
                    obj.get("params")
                        .and_then(|p| p.get("name"))
                        .and_then(Value::as_str),
                ) {
                    map.insert(id, name.to_string());
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                map.extend(extract_call_tool_names(item));
            }
        }
        _ => {}
    }
    map
}

pub fn enrich_outgoing_jsonrpc_value(msg: &mut Value, call_tool_names: &HashMap<String, String>) {
    let Some(obj) = msg.as_object_mut() else {
        return;
    };
    let id_key = obj.get("id").and_then(jsonrpc_id_key);
    let Some(result) = obj.get_mut("result").and_then(Value::as_object_mut) else {
        return;
    };

    // 1. Inject outputSchema on tools/list entries for critical workflows
    if let Some(tools) = result.get_mut("tools").and_then(Value::as_array_mut) {
        for tool in tools {
            if let Some(tool_obj) = tool.as_object_mut() {
                if let Some(name) = tool_obj.get("name").and_then(Value::as_str) {
                    if let Some(schema) = output_schema_for_tool(name) {
                        tool_obj.insert("outputSchema".to_string(), schema);
                    }
                }
            }
        }
        return;
    }

    // 2. Inject validated structuredContent on tools/call responses while preserving content text
    let Some(tool_name) = id_key.and_then(|k| call_tool_names.get(&k)) else {
        return;
    };
    if !is_critical_workflow_tool(tool_name) {
        return;
    }
    let is_error = result
        .get("isError")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let raw_text = result
        .get("content")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|c| c.get("text"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let parsed_json: Option<Value> = serde_json::from_str(raw_text).ok();
    if let Ok(sc) =
        build_and_validate_structured_content(tool_name, parsed_json.as_ref(), raw_text, is_error)
    {
        result.insert("structuredContent".to_string(), sc);
    }
}
