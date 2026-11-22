//! Integration & tool catalog bridge delegating directly to CEMP's authoritative Rust backend.

use crate::mcp_client::McpHttpToolDefinition;
use crate::state::validate_profiles;
use crate::supervisor::ServerSupervisor;
use cemp_mcp::desktop_introspection::{
    build_catalog_snapshot, build_integrations_report, extract_schema_parameters,
    map_tool_to_integration_id, CatalogSnapshotReport, CatalogToolDetail,
    PlatformIntegrationsReport,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCatalogResponse {
    pub mode: String, // "live" | "offline"
    pub snapshot: CatalogSnapshotReport,
}

pub async fn get_integrations_inventory(workspace: &Path) -> PlatformIntegrationsReport {
    build_integrations_report(workspace).await
}

/// Returns the tool catalog. When the managed server is RUNNING and verified live `tools/list`
/// definitions are available, overlays live descriptions/schemas/active flags from the running
/// MCP session (`mode = "live"`). Otherwise generates the canonical registry snapshot (`mode = "offline"`).
pub async fn get_tool_catalog_snapshot(
    supervisor: &ServerSupervisor,
    workspace: &Path,
    configured_profiles: &[String],
) -> Result<ToolCatalogResponse, String> {
    let profiles = validate_profiles(configured_profiles)?;
    let mut snapshot = build_catalog_snapshot(workspace, &profiles);

    if let Some(live_defs) = supervisor.live_tools_snapshot().await {
        let live_map: BTreeMap<String, McpHttpToolDefinition> =
            live_defs.into_iter().map(|t| (t.name.clone(), t)).collect();
        let meta_catalog = cemp_mcp::catalog::build_platform_tool_catalog();
        let meta_map: BTreeMap<String, _> = meta_catalog
            .iter()
            .map(|m| (m.tool_name.clone(), m))
            .collect();

        for tool in &mut snapshot.tools {
            if let Some(live) = live_map.get(&tool.tool_name) {
                tool.active = true;
                if let Some(ref desc) = live.description {
                    tool.description = desc.clone();
                }
                tool.input_schema = live.input_schema.clone();
                let (req, opt) = extract_schema_parameters(&tool.input_schema);
                tool.required_parameters = req;
                tool.optional_parameters = opt;
            } else {
                tool.active = false;
            }
            if let Some(meta) = meta_map.get(&tool.tool_name) {
                tool.integration_id = map_tool_to_integration_id(meta).to_string();
            }
        }
        snapshot.source_mode = "live".to_string();
        return Ok(ToolCatalogResponse {
            mode: "live".to_string(),
            snapshot,
        });
    }

    Ok(ToolCatalogResponse {
        mode: "offline".to_string(),
        snapshot,
    })
}

pub async fn get_single_tool_detail(
    supervisor: &ServerSupervisor,
    workspace: &Path,
    configured_profiles: &[String],
    tool_name: &str,
) -> Result<CatalogToolDetail, String> {
    let catalog = get_tool_catalog_snapshot(supervisor, workspace, configured_profiles).await?;
    catalog
        .snapshot
        .tools
        .into_iter()
        .find(|t| t.tool_name == tool_name)
        .ok_or_else(|| format!("MCP tool '{tool_name}' not found in CEMP catalog"))
}
