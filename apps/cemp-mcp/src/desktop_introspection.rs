//! Canonical tool catalog and integration discovery snapshots for CEMP Desktop & CLI.
//!
//! Reuses `CempServer`, `tools::handle_system_info`, and worker discovery locators so
//! desktop views never duplicate tool schemas, profile logic, or platform detection.

use crate::catalog::{build_profile_summaries, is_tool_active_for_profiles};
use crate::tools;
use crate::workers::{autocad, rfem, sap2000};
use crate::workflows::python_runtime::resolve_default_python_config;
use crate::CempServer;
use cemp_adapter_api::{
    McpProfile, OperationDescriptor, PermissionScope, ProfileSummary, ToolCatalogMetadata,
    ToolRiskClass, VerificationLevel,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolParameterInfo {
    pub name: String,
    pub param_type: String,
    pub description: Option<String>,
    pub required: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogToolDetail {
    pub tool_name: String,
    pub profile: McpProfile,
    pub domain: String,
    pub integration_id: String,
    pub always_loaded: bool,
    pub active: bool,
    pub description: String,
    pub summary: String,
    pub risk_code: String,
    pub risk_class: ToolRiskClass,
    pub permission_scope: PermissionScope,
    pub requires_approval: bool,
    pub requires_preview_token: bool,
    pub registers_manifest_artifact: bool,
    pub max_verification_level: VerificationLevel,
    pub paired_tool: Option<String>,
    pub preconditions: Vec<String>,
    pub tags: Vec<String>,
    pub required_parameters: Vec<ToolParameterInfo>,
    pub optional_parameters: Vec<ToolParameterInfo>,
    pub input_schema: Value,
    pub operations: Vec<OperationDescriptor>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogSnapshotReport {
    pub schema_version: String,
    pub cemp_version: String,
    pub source_mode: String,
    pub total_tools: usize,
    pub total_operations: usize,
    pub active_profiles: Vec<McpProfile>,
    pub profile_summaries: Vec<ProfileSummary>,
    pub tools: Vec<CatalogToolDetail>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntegrationInventoryItem {
    pub id: String,
    pub name: String,
    pub category: String,
    pub profile: McpProfile,
    pub cemp_supported: bool,
    pub supported_oses: Vec<String>,
    pub os_supported: bool,
    pub installed_on_machine: bool,
    pub detected_version: Option<String>,
    pub detected_path: Option<String>,
    pub worker_available: bool,
    pub worker_path: Option<String>,
    pub runtime_available: bool,
    pub runtime_details: String,
    pub connected_and_operational: bool,
    #[serde(default)]
    pub installation_status: String,
    #[serde(default)]
    pub connectivity_status: String,
    #[serde(default)]
    pub capability_status: String,
    #[serde(default)]
    pub capability_notes: Vec<String>,
    pub configuration_required: bool,
    pub configuration_requirements: Vec<String>,
    pub status_code: String,
    pub explanation: String,
    pub related_tool_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformIntegrationsReport {
    pub schema_version: String,
    pub cemp_version: String,
    pub os: String,
    pub arch: String,
    pub workspace_path: String,
    pub system_info: tools::SystemInfoReport,
    pub dotnet_runtime_installed: bool,
    pub dotnet_sdk_installed: bool,
    pub python_runtime_available: bool,
    pub python_version: Option<String>,
    pub total_integrations: usize,
    pub detected_applications_count: usize,
    pub available_workers_count: usize,
    pub integrations: Vec<IntegrationInventoryItem>,
}

/// Maps a catalog tool's domain/name to a canonical integration identifier.
pub fn map_tool_to_integration_id(meta: &ToolCatalogMetadata) -> &'static str {
    let name = meta.tool_name.as_str();
    let domain = meta.domain.as_str();
    if name.starts_with("cemp_autocad_") || domain.contains("autocad") {
        "autocad"
    } else if name.starts_with("cemp_rfem_") || domain == "rfem" {
        "rfem"
    } else if name.starts_with("cemp_sap2000_") || domain == "sap2000" {
        "sap2000"
    } else if name.starts_with("cemp_excel_") || domain == "excel" {
        "excel"
    } else if name.starts_with("cemp_schedule_") || domain == "schedule" || domain == "primavera" {
        "primavera"
    } else if name.starts_with("cemp_python_") || domain == "python" {
        "python_runtime"
    } else if domain == "blender" {
        "blender"
    } else if name.starts_with("cemp_dxf_") || domain == "dxf" || domain == "cad" {
        "headless_dxf"
    } else if name.starts_with("cemp_dask_")
        || name == "cemp_structural_verify"
        || domain == "dask"
        || domain == "structural"
    {
        "structural_dask"
    } else {
        "core"
    }
}

/// Extracts required and optional parameter descriptors from an MCP JSON input schema.
pub fn extract_schema_parameters(
    schema: &Value,
) -> (Vec<ToolParameterInfo>, Vec<ToolParameterInfo>) {
    let required_set: BTreeSet<String> = schema
        .get("required")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default();

    let mut required = Vec::new();
    let mut optional = Vec::new();

    if let Some(props) = schema.get("properties").and_then(Value::as_object) {
        for (name, prop_val) in props {
            let param_type = prop_val
                .get("type")
                .and_then(|v| {
                    if let Some(s) = v.as_str() {
                        Some(s.to_string())
                    } else if let Some(arr) = v.as_array() {
                        let parts: Vec<&str> = arr.iter().filter_map(Value::as_str).collect();
                        if parts.is_empty() {
                            None
                        } else {
                            Some(parts.join(" | "))
                        }
                    } else {
                        None
                    }
                })
                .or_else(|| {
                    prop_val
                        .get("$ref")
                        .and_then(Value::as_str)
                        .map(|r| r.rsplit('/').next().unwrap_or(r).to_string())
                })
                .or_else(|| {
                    prop_val
                        .get("anyOf")
                        .or_else(|| prop_val.get("oneOf"))
                        .and_then(Value::as_array)
                        .map(|variants| {
                            let names: Vec<String> = variants
                                .iter()
                                .filter_map(|v| {
                                    v.get("type")
                                        .and_then(Value::as_str)
                                        .map(ToString::to_string)
                                        .or_else(|| {
                                            v.get("$ref").and_then(Value::as_str).map(|r| {
                                                r.rsplit('/').next().unwrap_or(r).to_string()
                                            })
                                        })
                                })
                                .collect();
                            if names.is_empty() {
                                "union".to_string()
                            } else {
                                names.join(" | ")
                            }
                        })
                })
                .unwrap_or_else(|| "any".to_string());

            let description = prop_val
                .get("description")
                .and_then(Value::as_str)
                .map(ToString::to_string);

            let is_req = required_set.contains(name);
            let info = ToolParameterInfo {
                name: name.clone(),
                param_type,
                description,
                required: is_req,
            };
            if is_req {
                required.push(info);
            } else {
                optional.push(info);
            }
        }
    }

    (required, optional)
}

/// Builds a complete catalog snapshot directly from `CempServer`'s canonical `ToolRouter` and `ToolCatalogMetadata`.
pub fn build_catalog_snapshot(
    workspace: &Path,
    active_profiles: &BTreeSet<McpProfile>,
) -> CatalogSnapshotReport {
    let server = CempServer::with_profiles(workspace.to_path_buf(), active_profiles.clone());
    let router_tools = server.tool_router.list_all();
    let router_map: BTreeMap<String, rmcp::model::Tool> = router_tools
        .into_iter()
        .map(|t| (t.name.to_string(), t))
        .collect();

    let catalog = server.catalog();
    let total_operations: usize = catalog.iter().map(|m| m.operations.len()).sum();
    let profile_summaries = build_profile_summaries(catalog, active_profiles);

    let mut tools_out = Vec::with_capacity(catalog.len());
    for meta in catalog {
        let router_tool = router_map.get(&meta.tool_name);
        let description = router_tool
            .and_then(|t| t.description.as_deref())
            .unwrap_or(&meta.summary)
            .to_string();
        let input_schema = router_tool
            .map(|t| Value::Object((*t.input_schema).clone()))
            .unwrap_or_else(|| serde_json::json!({"type": "object"}));
        let (required_parameters, optional_parameters) = extract_schema_parameters(&input_schema);

        tools_out.push(CatalogToolDetail {
            tool_name: meta.tool_name.clone(),
            profile: meta.profile,
            domain: meta.domain.clone(),
            integration_id: map_tool_to_integration_id(meta).to_string(),
            always_loaded: meta.always_loaded,
            active: is_tool_active_for_profiles(&meta.tool_name, active_profiles, catalog),
            description,
            summary: meta.summary.clone(),
            risk_code: meta.risk_code.clone(),
            risk_class: meta.risk_class,
            permission_scope: meta.permission_scope,
            requires_approval: meta.requires_approval,
            requires_preview_token: meta.requires_preview_token,
            registers_manifest_artifact: meta.registers_manifest_artifact,
            max_verification_level: meta.max_verification_level,
            paired_tool: meta.paired_tool.clone(),
            preconditions: meta.preconditions.clone(),
            tags: meta.tags.clone(),
            required_parameters,
            optional_parameters,
            input_schema,
            operations: meta.operations.clone(),
        });
    }

    CatalogSnapshotReport {
        schema_version: "cemp.mcp.catalog.v1".to_string(),
        cemp_version: env!("CARGO_PKG_VERSION").to_string(),
        source_mode: "offline".to_string(),
        total_tools: tools_out.len(),
        total_operations,
        active_profiles: active_profiles.iter().copied().collect(),
        profile_summaries,
        tools: tools_out,
    }
}

fn count_tools_for_integration(catalog: &[ToolCatalogMetadata], integration_id: &str) -> usize {
    catalog
        .iter()
        .filter(|meta| map_tool_to_integration_id(meta) == integration_id)
        .count()
}

fn extract_detected_path(details: Option<&str>) -> Option<String> {
    let raw = details?;
    if let Some(idx) = raw.find("verified at ") {
        let tail = raw[idx + "verified at ".len()..].trim();
        let path_part = tail.split(';').next().unwrap_or(tail).trim();
        if !path_part.is_empty() {
            return Some(path_part.to_string());
        }
    }
    None
}

fn extract_detected_version(details: Option<&str>, prefix: &str) -> Option<String> {
    let raw = details?;
    if let Some(pos) = raw.find(prefix) {
        let after = raw[pos + prefix.len()..].trim();
        let token = after.split_whitespace().next()?;
        if !token.is_empty() && token.chars().any(|c| c.is_ascii_digit()) {
            return Some(
                token
                    .trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '.')
                    .to_string(),
            );
        }
    }
    None
}

/// Builds the full integration & worker inventory using CEMP's authoritative host detectors.
pub async fn build_integrations_report(workspace: &Path) -> PlatformIntegrationsReport {
    build_integrations_report_with_resources(workspace, None).await
}

pub async fn build_integrations_report_with_resources(
    workspace: &Path,
    resource_dir: Option<&Path>,
) -> PlatformIntegrationsReport {
    let sys = tools::handle_system_info(workspace);
    let catalog = crate::catalog::build_platform_tool_catalog();
    let is_windows = sys.os == "windows";

    let autocad_worker = autocad::locate_autocad_worker_exe();
    let sap2000_worker = sap2000::locate_sap2000_worker_exe();
    let rfem_script = rfem::locate_rfem_worker_script();
    let rfem_python = rfem::locate_rfem_python_exe();

    let py_cfg = resolve_default_python_config(workspace);
    let py_mgr = cemp_python_runtime::PythonWorkerManager::with_default_registry(py_cfg)
        .expect("built-in Python worker registry is always valid");
    let py_runtime = py_mgr.inspect_runtime(false).await;
    let py_worker_ready = py_runtime.worker_root_exists;
    let py_diagnostic = py_runtime.discovery_diagnostics.first();
    let py_version = py_runtime
        .selected_interpreter
        .as_ref()
        .map(|i| i.version.to_string());
    let py_exe = py_runtime
        .selected_interpreter
        .as_ref()
        .map(|i| i.executable.to_string_lossy().to_string());
    let py_diag_summary = if py_runtime.available {
        format!(
            "Python {} verified at {}",
            py_version.as_deref().unwrap_or("unknown"),
            py_exe.as_deref().unwrap_or("unknown")
        )
    } else {
        py_diagnostic.map(|d| d.message.clone()).unwrap_or_else(|| {
            format!(
                "Compatible Python interpreter ({}) not detected.",
                py_runtime.supported_version_range
            )
        })
    };

    let autocad_live_instances = if is_windows {
        let dir = std::env::var_os(autocad::AUTOCAD_INSTANCE_DIR_ENV)
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("LOCALAPPDATA").map(|p| {
                    std::path::PathBuf::from(p)
                        .join("CEMP")
                        .join("autocad")
                        .join("instances")
                })
            });
        dir.and_then(|d| std::fs::read_dir(d).ok())
            .map(|entries| {
                entries
                    .filter_map(|e| e.ok())
                    .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("json"))
                    .count()
            })
            .unwrap_or(0)
    } else {
        0
    };

    let rfem_api_key_present = std::env::var("CEMP_RFEM_API_KEY")
        .ok()
        .is_some_and(|v| !v.trim().is_empty())
        || std::env::var("DLUBAL_API_KEY")
            .ok()
            .is_some_and(|v| !v.trim().is_empty());

    let rfem_grpc_reachable = if is_windows && sys.rfem_installed {
        std::net::TcpStream::connect_timeout(
            &"127.0.0.1:9000".parse().unwrap(),
            std::time::Duration::from_millis(120),
        )
        .is_ok()
    } else {
        false
    };

    let primavera_matrix = cemp_primavera::default_primavera_capability_matrix();

    let mut integrations = Vec::new();

    // 1. Autodesk AutoCAD
    {
        let worker_ok = autocad_worker.is_some() && sys.dotnet_runtime_installed;
        let connected =
            is_windows && sys.autocad_installed && worker_ok && autocad_live_instances > 0;
        let (status_code, config_req, explanation) = if !is_windows {
            (
                "UNSUPPORTED_OS",
                false,
                "Live AutoCAD integration requires Windows. Headless DXF engine remains active on this OS.".to_string(),
            )
        } else if !sys.autocad_installed {
            (
                "NOT_INSTALLED",
                false,
                sys.autocad_details.clone().unwrap_or_else(|| {
                    "Autodesk AutoCAD is not installed on this machine.".to_string()
                }),
            )
        } else if autocad_worker.is_none() {
            (
                "WORKER_MISSING",
                true,
                "AutoCAD is installed, but Cemp.AutoCad.Worker.exe was not found.".to_string(),
            )
        } else if !sys.dotnet_runtime_installed {
            (
                "REQUIRES_CONFIGURATION",
                true,
                "AutoCAD worker found, but .NET runtime was not detected.".to_string(),
            )
        } else if autocad_live_instances == 0 {
            (
                "AVAILABLE_NOT_CONNECTED",
                true,
                "AutoCAD and CEMP worker are installed; start AutoCAD with CEMP.AutoCad.bundle loaded to attach a live session.".to_string(),
            )
        } else {
            (
                "OPERATIONAL",
                false,
                format!("Connected to {autocad_live_instances} active AutoCAD instance(s)."),
            )
        };

        let install_st = if !is_windows {
            "UNSUPPORTED_OS"
        } else if sys.autocad_installed {
            "INSTALLED"
        } else {
            "NOT_INSTALLED"
        };
        let connect_st = if connected {
            "CONNECTED"
        } else if is_windows && sys.autocad_installed && worker_ok {
            "NOT_CONNECTED"
        } else {
            "UNAVAILABLE"
        };
        let cap_st = if connected {
            "FULL"
        } else if is_windows && sys.autocad_installed && worker_ok {
            "PARTIAL"
        } else {
            "UNAVAILABLE"
        };
        let cap_notes = vec![if connected {
            "Interactive AutoCAD COM session attached and operational.".to_string()
        } else if is_windows && sys.autocad_installed && worker_ok {
            "Installed + worker ready; acoreconsole headless supported, interactive attach requires running AutoCAD session with CEMP.AutoCad.bundle.".to_string()
        } else {
            "Use Headless DXF engine for non-COM drawing inspection and edits.".to_string()
        }];

        integrations.push(IntegrationInventoryItem {
            id: "autocad".to_string(),
            name: "Autodesk AutoCAD".to_string(),
            category: "CAD / Drafting".to_string(),
            profile: McpProfile::Cad,
            cemp_supported: true,
            supported_oses: vec!["windows".to_string()],
            os_supported: is_windows,
            installed_on_machine: sys.autocad_installed,
            detected_version: extract_detected_version(sys.autocad_details.as_deref(), "AutoCAD"),
            detected_path: extract_detected_path(sys.autocad_details.as_deref()),
            worker_available: autocad_worker.is_some(),
            worker_path: autocad_worker
                .as_ref()
                .map(|p| p.to_string_lossy().to_string()),
            runtime_available: is_windows && sys.dotnet_runtime_installed,
            runtime_details: if sys.dotnet_runtime_installed {
                ".NET Runtime available".to_string()
            } else {
                ".NET Runtime not detected".to_string()
            },
            connected_and_operational: connected,
            installation_status: install_st.to_string(),
            connectivity_status: connect_st.to_string(),
            capability_status: cap_st.to_string(),
            capability_notes: cap_notes,
            configuration_required: config_req,
            configuration_requirements: vec![
                "Licensed Autodesk AutoCAD on Windows".to_string(),
                "Cemp.AutoCad.Worker.exe and CEMP.AutoCad.bundle plugin loaded in AutoCAD"
                    .to_string(),
            ],
            status_code: status_code.to_string(),
            explanation,
            related_tool_count: count_tools_for_integration(&catalog, "autocad"),
        });
    }

    // 2. Dlubal RFEM 6
    {
        let worker_ok = rfem_script.is_some();
        let runtime_ok = rfem_python.is_some();
        let connected = is_windows
            && sys.rfem_installed
            && worker_ok
            && runtime_ok
            && rfem_api_key_present
            && rfem_grpc_reachable;
        let (status_code, config_req, explanation) = if !is_windows {
            (
                "UNSUPPORTED_OS",
                false,
                "Dlubal RFEM 6 gRPC integration is supported on Windows x64.".to_string(),
            )
        } else if !sys.rfem_installed {
            (
                "NOT_INSTALLED",
                false,
                sys.rfem_details
                    .clone()
                    .unwrap_or_else(|| "Dlubal RFEM 6 (RFEM6.exe) not detected.".to_string()),
            )
        } else if !worker_ok {
            (
                "WORKER_MISSING",
                true,
                "RFEM 6 is installed, but cemp_rfem_worker.py was not located.".to_string(),
            )
        } else if !runtime_ok {
            (
                "REQUIRES_CONFIGURATION",
                true,
                "RFEM 6 detected, but compatible RFEM Python interpreter (dlubal.api) was not found.".to_string(),
            )
        } else if !rfem_api_key_present {
            (
                "REQUIRES_CONFIGURATION",
                true,
                "RFEM 6 and worker are available; launch RFEM 6 with gRPC API enabled and configure CEMP_RFEM_API_KEY / Dlubal API key.".to_string(),
            )
        } else if !rfem_grpc_reachable {
            (
                "AVAILABLE_NOT_CONNECTED",
                true,
                "RFEM 6, worker, Python runtime, and API key are configured, but localhost:9000 gRPC endpoint is not currently listening.".to_string(),
            )
        } else {
            (
                "OPERATIONAL",
                false,
                "RFEM 6 gRPC port 9000 reachable with worker, Python runtime, and API key configured.".to_string(),
            )
        };

        let install_st = if !is_windows {
            "UNSUPPORTED_OS"
        } else if sys.rfem_installed {
            "INSTALLED"
        } else {
            "NOT_INSTALLED"
        };
        let connect_st = if connected {
            "CONNECTED"
        } else if is_windows && sys.rfem_installed {
            "NOT_CONNECTED"
        } else {
            "UNAVAILABLE"
        };
        let cap_st = if connected {
            "FULL"
        } else if is_windows && sys.rfem_installed && worker_ok && runtime_ok {
            if rfem_api_key_present {
                "PARTIAL"
            } else {
                "BLOCKED"
            }
        } else {
            "UNAVAILABLE"
        };

        integrations.push(IntegrationInventoryItem {
            id: "rfem".to_string(),
            name: "Dlubal RFEM 6".to_string(),
            category: "Structural Analysis (FEM)".to_string(),
            profile: McpProfile::Rfem,
            cemp_supported: true,
            supported_oses: vec!["windows".to_string()],
            os_supported: is_windows,
            installed_on_machine: sys.rfem_installed,
            detected_version: extract_detected_version(sys.rfem_details.as_deref(), "RFEM"),
            detected_path: extract_detected_path(sys.rfem_details.as_deref()),
            worker_available: worker_ok,
            worker_path: rfem_script
                .as_ref()
                .map(|p| p.to_string_lossy().to_string()),
            runtime_available: runtime_ok,
            runtime_details: rfem_python
                .as_ref()
                .map(|p| format!("RFEM Python at {}", p.display()))
                .unwrap_or_else(|| "RFEM Python interpreter not detected".to_string()),
            connected_and_operational: connected,
            installation_status: install_st.to_string(),
            connectivity_status: connect_st.to_string(),
            capability_status: cap_st.to_string(),
            capability_notes: vec![explanation.clone()],
            configuration_required: config_req,
            configuration_requirements: vec![
                "Licensed Dlubal RFEM 6 with gRPC API enabled on 127.0.0.1:9000".to_string(),
                "Dlubal API key (CEMP_RFEM_API_KEY) and dlubal.api Python environment".to_string(),
            ],
            status_code: status_code.to_string(),
            explanation,
            related_tool_count: count_tools_for_integration(&catalog, "rfem"),
        });
    }

    // 3. CSI SAP2000
    {
        let worker_ok = sap2000_worker.is_some();
        let (status_code, config_req, explanation) = if !is_windows {
            (
                "UNSUPPORTED_OS",
                false,
                "CSI SAP2000 OAPI integration is Windows-only.".to_string(),
            )
        } else if !sys.sap2000_installed {
            (
                "NOT_INSTALLED",
                false,
                sys.sap2000_details
                    .clone()
                    .unwrap_or_else(|| "CSI SAP2000 executable not detected.".to_string()),
            )
        } else if !worker_ok {
            (
                "WORKER_MISSING",
                true,
                "SAP2000 is installed, but Cemp.Sap2000.Worker.exe was not found.".to_string(),
            )
        } else if !sys.dotnet_runtime_installed {
            (
                "REQUIRES_CONFIGURATION",
                true,
                "SAP2000 worker found, but .NET runtime was not detected.".to_string(),
            )
        } else {
            (
                "AVAILABLE_NOT_CONNECTED",
                false,
                sys.sap2000_details.clone().unwrap_or_else(|| "SAP2000 and CEMP .NET worker are available; run cemp_rfem/sap2000 health to attach OAPI.".to_string()),
            )
        };

        let install_st = if !is_windows {
            "UNSUPPORTED_OS"
        } else if sys.sap2000_installed {
            "INSTALLED"
        } else {
            "NOT_INSTALLED"
        };
        let ready_on_demand =
            is_windows && sys.sap2000_installed && worker_ok && sys.dotnet_runtime_installed;
        let connect_st = if ready_on_demand {
            "ON_DEMAND_STA_COM"
        } else {
            "UNAVAILABLE"
        };
        let cap_st = if ready_on_demand {
            "FULL"
        } else if worker_ok && sys.dotnet_runtime_installed {
            "MOCK_ONLY"
        } else {
            "UNAVAILABLE"
        };
        let sap_matrix_summary =
            cemp_structural::build_baseline_sap2000_capability_matrix().summary();
        let sap_discovery_count = cemp_structural::build_sap2000_bilingual_discovery_index().len();
        let cap_notes = vec![
            explanation.clone(),
            format!(
                "SAP2000 capability matrix: {} cells ({} live-validated, {} independently checked, {} contract-only, {} unverified); {} bilingual discovery signatures.",
                sap_matrix_summary.total_cells,
                sap_matrix_summary.live_host_validated_cells,
                sap_matrix_summary.independently_checked_cells,
                sap_matrix_summary.contract_only_cells,
                sap_matrix_summary.unverified_cells,
                sap_discovery_count
            ),
        ];

        integrations.push(IntegrationInventoryItem {
            id: "sap2000".to_string(),
            name: "CSI SAP2000".to_string(),
            category: "Structural Analysis (FEM)".to_string(),
            profile: McpProfile::Sap2000,
            cemp_supported: true,
            supported_oses: vec!["windows".to_string()],
            os_supported: is_windows,
            installed_on_machine: sys.sap2000_installed,
            detected_version: extract_detected_version(sys.sap2000_details.as_deref(), "SAP2000"),
            detected_path: extract_detected_path(sys.sap2000_details.as_deref()),
            worker_available: worker_ok,
            worker_path: sap2000_worker
                .as_ref()
                .map(|p| p.to_string_lossy().to_string()),
            runtime_available: is_windows && sys.dotnet_runtime_installed,
            runtime_details: if sys.dotnet_runtime_installed {
                ".NET Runtime available".to_string()
            } else {
                ".NET Runtime not detected".to_string()
            },
            connected_and_operational: false,
            installation_status: install_st.to_string(),
            connectivity_status: connect_st.to_string(),
            capability_status: cap_st.to_string(),
            capability_notes: cap_notes,
            configuration_required: config_req,
            configuration_requirements: vec![
                "Licensed CSI SAP2000 on Windows with SAP2000v1.dll OAPI".to_string(),
                "Cemp.Sap2000.Worker.exe and .NET 10 runtime".to_string(),
            ],
            status_code: status_code.to_string(),
            explanation,
            related_tool_count: count_tools_for_integration(&catalog, "sap2000"),
        });
    }

    // 4. Microsoft Excel & Headless OOXML Engine
    {
        let explanation = if sys.excel_installed {
            "Headless Rust OOXML engine is operational; desktop Microsoft Excel is also installed."
                .to_string()
        } else {
            "Headless Rust OOXML engine (calamine / rust_xlsxwriter) is operational without desktop Excel.".to_string()
        };
        integrations.push(IntegrationInventoryItem {
            id: "excel".to_string(),
            name: "Microsoft Excel & OOXML Engine".to_string(),
            category: "Spreadsheets & BOQ".to_string(),
            profile: McpProfile::Excel,
            cemp_supported: true,
            supported_oses: vec![
                "windows".to_string(),
                "macos".to_string(),
                "linux".to_string(),
            ],
            os_supported: true,
            installed_on_machine: sys.excel_installed,
            detected_version: None,
            detected_path: extract_detected_path(sys.excel_details.as_deref()),
            worker_available: true,
            worker_path: Some("built-in (cemp-excel)".to_string()),
            runtime_available: true,
            runtime_details: "Native Rust OOXML engine active".to_string(),
            connected_and_operational: true,
            installation_status: if sys.excel_installed { "INSTALLED" } else { "BUILTIN_ONLY" }.to_string(),
            connectivity_status: if is_windows && sys.excel_installed { "COM_AVAILABLE" } else { "BUILTIN" }.to_string(),
            capability_status: if is_windows && sys.excel_installed { "FULL" } else { "PARTIAL" }.to_string(),
            capability_notes: vec![if is_windows && sys.excel_installed {
                "Headless OOXML patching + Windows Microsoft Excel COM formula recalculation available.".to_string()
            } else {
                "Headless OOXML read/patch ready; live Excel COM formula recalculation unavailable.".to_string()
            }],
            configuration_required: false,
            configuration_requirements: vec![
                "Optional: Microsoft Excel on Windows for live formula recalculation".to_string(),
            ],
            status_code: "OPERATIONAL".to_string(),
            explanation,
            related_tool_count: count_tools_for_integration(&catalog, "excel"),
        });
    }

    // 5. Primavera P6 & CPM Schedule Engine
    {
        let (cap_status, cap_notes) =
            classify_primavera_desktop_capability(sys.primavera_installed, &primavera_matrix);
        let detected_path = extract_detected_path(sys.primavera_details.as_deref());
        let detected_version =
            extract_primavera_version(sys.primavera_details.as_deref(), detected_path.as_deref());
        let explanation = if sys.primavera_installed {
            "Rust deterministic CPM engine and XER/PMXML/PDF parsers are operational (offline file exchange); Primavera P6 Professional desktop installation detected, live P6 host import/re-export unverified.".to_string()
        } else {
            "Rust deterministic CPM engine and XER/PMXML/PDF parsers are operational (offline file exchange; Primavera desktop client not installed).".to_string()
        };
        integrations.push(IntegrationInventoryItem {
            id: "primavera".to_string(),
            name: "Primavera P6 & CPM Schedule".to_string(),
            category: "Project Scheduling".to_string(),
            profile: McpProfile::Schedule,
            cemp_supported: true,
            supported_oses: vec![
                "windows".to_string(),
                "macos".to_string(),
                "linux".to_string(),
            ],
            os_supported: true,
            installed_on_machine: sys.primavera_installed,
            detected_version,
            detected_path,
            worker_available: true,
            worker_path: Some("built-in (cemp-schedule / cemp-primavera)".to_string()),
            runtime_available: true,
            runtime_details: "Native Rust CPM & XER/PMXML offline engine active".to_string(),
            connected_and_operational: true,
            installation_status: if sys.primavera_installed {
                "INSTALLED"
            } else {
                "BUILTIN_ONLY"
            }
            .to_string(),
            connectivity_status: if sys.primavera_installed {
                "APP_DETECTED_BUILTIN_PARSER"
            } else {
                "BUILTIN"
            }
            .to_string(),
            capability_status: cap_status.to_string(),
            capability_notes: cap_notes,
            configuration_required: false,
            configuration_requirements: vec![
                "Optional: Oracle Primavera P6 Professional on Windows for operator-executed GUI import/re-export".to_string(),
                "Optional: Authoritative Oracle p6apibo.xsd schema bundle for local XSD validation".to_string(),
            ],
            status_code: "OPERATIONAL".to_string(),
            explanation,
            related_tool_count: count_tools_for_integration(&catalog, "primavera"),
        });
    }

    // 6. Headless DXF & Geometry Engine
    {
        integrations.push(IntegrationInventoryItem {
            id: "headless_dxf".to_string(),
            name: "Headless DXF & 2D Geometry".to_string(),
            category: "CAD / Geometry".to_string(),
            profile: McpProfile::Cad,
            cemp_supported: true,
            supported_oses: vec!["windows".to_string(), "macos".to_string(), "linux".to_string()],
            os_supported: true,
            installed_on_machine: true,
            detected_version: Some(env!("CARGO_PKG_VERSION").to_string()),
            detected_path: Some("built-in (cemp-geometry / cemp-dxf)".to_string()),
            worker_available: true,
            worker_path: Some("built-in (cemp-dxf)".to_string()),
            runtime_available: true,
            runtime_details: "Native Rust geometry & DXF engine active".to_string(),
            connected_and_operational: true,
            installation_status: "BUILTIN".to_string(),
            connectivity_status: "BUILTIN".to_string(),
            capability_status: "FULL".to_string(),
            capability_notes: vec!["Headless DXF geometry engine operational.".to_string()],
            configuration_required: false,
            configuration_requirements: Vec::new(),
            status_code: "OPERATIONAL".to_string(),
            explanation: "Cross-platform Rust geometry validation, DXF roundtrip, and quantity takeoff engine is ready.".to_string(),
            related_tool_count: count_tools_for_integration(&catalog, "headless_dxf"),
        });
    }

    // 7. Python Engineering Worker Runtime
    {
        let operational = py_runtime.available && py_runtime.execution_enabled;
        let (status_code, explanation) = if !py_worker_ready
            || py_diagnostic
                .is_some_and(|d| d.code == cemp_python_runtime::codes::ERR_PYTHON_WORKER_NOT_FOUND)
        {
            ("WORKER_MISSING", py_diag_summary.clone())
        } else if !py_runtime.available {
            ("NOT_INSTALLED", py_diag_summary.clone())
        } else if !py_runtime.execution_enabled {
            (
                "REQUIRES_CONFIGURATION",
                "Python worker execution is disabled by CEMP_PYTHON_DISABLE_EXECUTION.".to_string(),
            )
        } else {
            (
                "OPERATIONAL",
                format!(
                    "Isolated Python engineering worker runtime ready (Python {}).",
                    py_version.as_deref().unwrap_or("unknown")
                ),
            )
        };

        integrations.push(IntegrationInventoryItem {
            id: "python_runtime".to_string(),
            name: "Python Engineering Runtime".to_string(),
            category: "Parametric & Scientific".to_string(),
            profile: McpProfile::Python,
            cemp_supported: true,
            supported_oses: vec![
                "windows".to_string(),
                "macos".to_string(),
                "linux".to_string(),
            ],
            os_supported: true,
            installed_on_machine: py_runtime.selected_interpreter.is_some(),
            detected_version: py_version.clone(),
            detected_path: py_exe.clone(),
            worker_available: py_worker_ready,
            worker_path: py_runtime.worker_root.clone(),
            runtime_available: py_runtime.available,
            runtime_details: py_diag_summary,
            connected_and_operational: operational,
            installation_status: if py_runtime.selected_interpreter.is_some() {
                "INSTALLED"
            } else {
                "NOT_INSTALLED"
            }
            .to_string(),
            connectivity_status: if operational { "READY" } else { "UNAVAILABLE" }.to_string(),
            capability_status: if operational { "FULL" } else { "UNAVAILABLE" }.to_string(),
            capability_notes: vec![explanation.clone()],
            configuration_required: !operational,
            configuration_requirements: vec![format!(
                "Python interpreter ({}) and CEMP Python worker files",
                py_runtime.supported_version_range
            )],
            status_code: status_code.to_string(),
            explanation,
            related_tool_count: count_tools_for_integration(&catalog, "python_runtime"),
        });
    }

    // 8. External Blender Lab MCP server
    {
        let launcher = crate::workflows::blender::configured_launcher(workspace, resource_dir);
        let configured = launcher.is_ok();
        let explanation = match &launcher {
            Ok(_) => "Blender Lab MCP launcher configured. An inspection call verifies the open Blender session.".to_string(),
            Err(error) => error.clone(),
        };
        integrations.push(IntegrationInventoryItem {
            id: "blender".to_string(),
            name: "Blender".to_string(),
            category: "Visualization".to_string(),
            profile: McpProfile::Blender,
            cemp_supported: true,
            supported_oses: vec![
                "windows".to_string(),
                "macos".to_string(),
                "linux".to_string(),
            ],
            os_supported: true,
            installed_on_machine: false,
            detected_version: None,
            detected_path: None,
            worker_available: configured,
            worker_path: launcher
                .ok()
                .map(|launcher| launcher.executable.to_string_lossy().into_owned()),
            runtime_available: configured,
            runtime_details: "Blender Lab MCP over local stdio".to_string(),
            connected_and_operational: false,
            installation_status: if configured {
                "MCP_CONFIGURED"
            } else {
                "UNKNOWN"
            }
            .to_string(),
            connectivity_status: "ON_DEMAND".to_string(),
            capability_status: if configured { "PARTIAL" } else { "UNAVAILABLE" }.to_string(),
            capability_notes: vec![
                "Reads scene data-block counts and the object hierarchy.".to_string()
            ],
            configuration_required: !configured,
            configuration_requirements: vec![
                "Blender 5.1+ with the included Blender Lab MCP add-on enabled".to_string(),
            ],
            status_code: if configured {
                "ON_DEMAND"
            } else {
                "REQUIRES_CONFIGURATION"
            }
            .to_string(),
            explanation,
            related_tool_count: count_tools_for_integration(&catalog, "blender"),
        });
    }

    // 9. Structural Verification & DASK Pipeline
    {
        integrations.push(IntegrationInventoryItem {
            id: "structural_dask".to_string(),
            name: "Structural Verification & DASK".to_string(),
            category: "Engineering Verification".to_string(),
            profile: McpProfile::Dask,
            cemp_supported: true,
            supported_oses: vec!["windows".to_string(), "macos".to_string(), "linux".to_string()],
            os_supported: true,
            installed_on_machine: true,
            detected_version: Some(env!("CARGO_PKG_VERSION").to_string()),
            detected_path: Some("built-in (cemp-structural / cemp-dask)".to_string()),
            worker_available: true,
            worker_path: Some("built-in (cemp-structural / cemp-dask)".to_string()),
            runtime_available: true,
            runtime_details: "Native Rust structural verification & DASK workflow engines active".to_string(),
            connected_and_operational: true,
            installation_status: "BUILTIN".to_string(),
            connectivity_status: "BUILTIN".to_string(),
            capability_status: "FULL".to_string(),
            capability_notes: vec!["Deterministic structural verification CHK-01..CHK-16 and DASK provenance operational.".to_string()],
            configuration_required: false,
            configuration_requirements: Vec::new(),
            status_code: "OPERATIONAL".to_string(),
            explanation: "Cross-platform structural verification (CHK-01..CHK-15) and DASK workflows are ready.".to_string(),
            related_tool_count: count_tools_for_integration(&catalog, "structural_dask"),
        });
    }

    let detected_applications_count = integrations
        .iter()
        .filter(|i| i.installed_on_machine)
        .count();
    let available_workers_count = integrations.iter().filter(|i| i.worker_available).count();

    PlatformIntegrationsReport {
        schema_version: "cemp.desktop.integrations.v1".to_string(),
        cemp_version: env!("CARGO_PKG_VERSION").to_string(),
        os: sys.os.clone(),
        arch: sys.arch.clone(),
        workspace_path: sys.workspace_path.clone(),
        system_info: sys.clone(),
        dotnet_runtime_installed: sys.dotnet_runtime_installed,
        dotnet_sdk_installed: sys.dotnet_sdk_installed,
        python_runtime_available: py_runtime.available,
        python_version: py_version,
        total_integrations: integrations.len(),
        detected_applications_count,
        available_workers_count,
        integrations,
    }
}

/// Structured Desktop inventory summary for Primavera P6 exchange and connected adapters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrimaveraDesktopStatusSummary {
    pub p6_professional_installed: bool,
    pub p6_professional_build: Option<String>,
    pub local_file_exchange_lane: String,
    pub connected_adapter_lane: String,
    pub offline_capabilities: Vec<String>,
    pub last_trusted_xsd_status: String,
    pub live_host_verification_status: String,
    pub operator_workflow_steps: Vec<String>,
}

/// Builds a Desktop-facing Primavera status summary separating offline file exchange
/// from optional connected adapters and reporting only verified host/XSD evidence.
pub fn build_primavera_desktop_status_summary(
    p6_professional_installed: bool,
    p6_professional_build: Option<&str>,
    matrix: &cemp_primavera::PrimaveraCapabilityMatrix,
) -> PrimaveraDesktopStatusSummary {
    let last_trusted_xsd_status = if matrix.has_verified_xsd() {
        "Executed local Oracle XSD validation verified".to_string()
    } else {
        "Unverified offline: no executed authoritative Oracle p6apibo.xsd validation on record"
            .to_string()
    };
    let live_host_verification_status =
        if matrix.has_verified_host_import() && matrix.has_verified_host_reexport() {
            "Verified: live P6 host import and re-export evidence present".to_string()
        } else {
            "Unverified: live P6 host import/re-export not executed for release".to_string()
        };

    PrimaveraDesktopStatusSummary {
        p6_professional_installed,
        p6_professional_build: p6_professional_build.map(str::to_string),
        local_file_exchange_lane: "Primavera P6 Professional Local File Exchange (XER / PMXML)"
            .to_string(),
        connected_adapter_lane:
            "Primavera P6 EPPM REST Adapter (disabled by default; unverified offline)".to_string(),
        offline_capabilities: vec![
            "XER read & relational audit (CP1254 Turkish / CP1252 / UTF-8)".to_string(),
            "PMXML bounded read & inventory".to_string(),
            "Deterministic CEMP CPM & progressed modes (P6-H4)".to_string(),
            "Preservation-first XER patch preview & atomic publishing (P6-H3)".to_string(),
            "ScheduleModel -> XER / PMXML & 6-sheet Cost/S-curve XLSX export".to_string(),
        ],
        last_trusted_xsd_status,
        live_host_verification_status,
        operator_workflow_steps: vec![
            "1. Open source .xer or .xml (PMXML) schedule artifact in workspace".to_string(),
            "2. Select target project_id and explicit text encoding (CP1254 / CP1252 / UTF-8)"
                .to_string(),
            "3. Review relational integrity audit, duplicates, and out-of-sequence warnings"
                .to_string(),
            "4. Preview preservation patch or what-if change and inspect CPM/cost delta"
                .to_string(),
            "5. Export approved evidence bundle (.xer/.xml/.xlsx + manifest.json) safely"
                .to_string(),
        ],
    }
}

/// Returns the single machine-readable P6-H12 workflow capability matrix used identically
/// by CEMP Desktop and MCP discovery surfaces.
pub fn get_primavera_workflow_capability_matrix() -> cemp_primavera::CompleteWorkflowCapabilityMatrix
{
    cemp_primavera::build_complete_workflow_capability_matrix()
}

/// Runtime capability availability check across all 6 functional tool families and target deployments.
pub fn query_runtime_primavera_capability(
    family: Option<cemp_primavera::WorkflowCapabilityFamily>,
    deployment: Option<cemp_primavera::PrimaveraTargetDeployment>,
    action: Option<cemp_primavera::CapabilityActionKind>,
) -> Vec<cemp_primavera::WorkflowCapabilityEntry> {
    let matrix = get_primavera_workflow_capability_matrix();
    cemp_primavera::query_workflow_capability(&matrix, family, deployment, action)
        .into_iter()
        .cloned()
        .collect()
}

/// Derives Desktop capability status and honest notes strictly from the
/// repository's [`cemp_primavera::PrimaveraCapabilityMatrix`]. Never promotes
/// `"FULL"` from file presence alone without executed XSD and P6 host evidence.
pub fn classify_primavera_desktop_capability(
    installed_on_machine: bool,
    matrix: &cemp_primavera::PrimaveraCapabilityMatrix,
) -> (&'static str, Vec<String>) {
    let status = matrix.desktop_capability_status();
    let xsd_status = if matrix.has_verified_xsd() {
        "executed XSD validation verified"
    } else {
        "authoritative Oracle XSD validation unverified"
    };
    let host_status = if matrix.has_verified_host_import() && matrix.has_verified_host_reexport() {
        "live P6 host import and re-export verified"
    } else {
        "live P6 host import/re-export unverified (operator GUI boundary)"
    };
    let install_note = if installed_on_machine {
        "Desktop P6 Professional installation detected locally."
    } else {
        "Desktop P6 Professional executable not detected locally."
    };

    let notes = vec![
        "Local lane: Primavera P6 Professional Local File Exchange (XER / PMXML) operational."
            .to_string(),
        "Connected lane: Primavera P6 EPPM REST Adapter (disabled by default; unverified offline)."
            .to_string(),
        "Offline capabilities: CEMP deterministic CPM, XER read/audit, and XER/PMXML export operational.".to_string(),
        install_note.to_string(),
        format!("Verification boundaries: {xsd_status}; {host_status}."),
    ];
    (status, notes)
}

fn extract_primavera_version(details: Option<&str>, path: Option<&str>) -> Option<String> {
    if let Some(p) = path {
        for segment in Path::new(p).components() {
            let s = segment.as_os_str().to_string_lossy();
            if s.chars().any(|c| c.is_ascii_digit())
                && s.contains('.')
                && s.chars().all(|c| c.is_ascii_digit() || c == '.')
            {
                return Some(s.to_string());
            }
        }
    }
    extract_detected_version(details, "Primavera P6")
}

/// Host/worker artifact & environment probe report for WF-01 repeatable release gates.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Wf01HostTransportProbeReport {
    pub schema_version: String,
    pub cemp_version: String,
    pub os: String,
    pub arch: String,
    pub process_username: String,
    pub autocad_worker_path: Option<String>,
    pub autocad_worker_sha256: Option<String>,
    pub sap2000_worker_path: Option<String>,
    pub sap2000_worker_sha256: Option<String>,
    pub autocad_host_installed: bool,
    pub autocad_detected_path: Option<String>,
    pub sap2000_host_installed: bool,
    pub sap2000_detected_path: Option<String>,
    pub autocad_gate_status: String,
    pub sap2000_gate_status: String,
    pub hkcu_isolation_note: String,
}

fn sha256_file_if_exists(path: Option<&String>) -> Option<String> {
    let p = path?;
    let bytes = std::fs::read(p).ok()?;
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(&bytes);
    Some(hex::encode(digest))
}

/// Captures a read-only WF-01 Windows host, worker artifact hash, and environment probe report.
pub async fn build_wf01_host_probe_report(workspace: &Path) -> Wf01HostTransportProbeReport {
    let report = build_integrations_report(workspace).await;
    let acad_item = report.integrations.iter().find(|i| i.id == "autocad");
    let sap_item = report.integrations.iter().find(|i| i.id == "sap2000");

    let autocad_worker_path = acad_item.and_then(|i| i.worker_path.clone());
    let sap2000_worker_path = sap_item.and_then(|i| i.worker_path.clone());
    let autocad_host_installed = acad_item.is_some_and(|i| i.installed_on_machine);
    let sap2000_host_installed = sap_item.is_some_and(|i| i.installed_on_machine);

    let process_username = std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "unknown".to_string());

    Wf01HostTransportProbeReport {
        schema_version: "cemp.wf01.host_probe.v1".to_string(),
        cemp_version: report.cemp_version,
        os: report.os,
        arch: report.arch,
        process_username,
        autocad_worker_sha256: sha256_file_if_exists(autocad_worker_path.as_ref()),
        autocad_worker_path,
        sap2000_worker_sha256: sha256_file_if_exists(sap2000_worker_path.as_ref()),
        sap2000_worker_path,
        autocad_host_installed,
        autocad_detected_path: acad_item.and_then(|i| i.detected_path.clone()),
        sap2000_host_installed,
        sap2000_detected_path: sap_item.and_then(|i| i.detected_path.clone()),
        autocad_gate_status: if autocad_host_installed {
            "ready_for_live_gate".to_string()
        } else {
            "host_blocked".to_string()
        },
        sap2000_gate_status: if sap2000_host_installed {
            "ready_for_live_gate".to_string()
        } else {
            "host_blocked".to_string()
        },
        hkcu_isolation_note:
            "Controlled read-only probe: user HKCU AutoCAD profile is never mutated by CEMP gate probes."
                .to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primavera_desktop_capability_never_claims_full_from_default_matrix() {
        let matrix = cemp_primavera::default_primavera_capability_matrix();
        let (status_installed, notes_installed) =
            classify_primavera_desktop_capability(true, &matrix);
        assert_eq!(status_installed, "PARTIAL");
        assert!(notes_installed.iter().any(|n| n.contains("unverified")));

        let (status_absent, _) = classify_primavera_desktop_capability(false, &matrix);
        assert_eq!(status_absent, "PARTIAL");
    }
}
