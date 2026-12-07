//! Integration & tool catalog bridge delegating directly to CEMP's authoritative Rust backend.

use crate::mcp_client::McpHttpToolDefinition;
use crate::state::{validate_profiles, DesktopLogStore, DesktopPaths, LogLevel};
use crate::supervisor::ServerSupervisor;
use cemp_mcp::desktop_introspection::{
    build_catalog_snapshot, build_integrations_report_with_resources, extract_schema_parameters,
    map_tool_to_integration_id, CatalogSnapshotReport, CatalogToolDetail,
    PlatformIntegrationsReport,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCatalogResponse {
    pub mode: String, // "live" | "offline"
    pub snapshot: CatalogSnapshotReport,
}

pub async fn get_integrations_inventory(
    workspace: &Path,
    paths: &DesktopPaths,
) -> PlatformIntegrationsReport {
    build_integrations_report_with_resources(workspace, paths.resource_dir.as_deref()).await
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

const AUTOCAD_BUNDLE_FILES: &[&str] = &[
    "PackageContents.xml",
    "Contents/Win64/Cemp.AutoCad.Plugin.dll",
    "Contents/Win64/Cemp.AutoCad.Core.dll",
    "Contents/Win64/Cemp.AutoCad.Contracts.dll",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BundleSyncOutcome {
    Installed,
    Updated,
    UpToDate,
}

fn find_packaged_autocad_bundle(paths: &DesktopPaths) -> Option<PathBuf> {
    let mut roots = Vec::new();
    if let Some(ref res_dir) = paths.resource_dir {
        roots.push(
            res_dir
                .join("staged")
                .join("workers")
                .join("autocad-bundle"),
        );
        roots.push(res_dir.join("workers").join("autocad-bundle"));
    }
    if let Ok(cur_exe) = std::env::current_exe() {
        if let Some(exe_dir) = cur_exe.parent() {
            roots.push(
                exe_dir
                    .join("staged")
                    .join("workers")
                    .join("autocad-bundle"),
            );
            roots.push(exe_dir.join("workers").join("autocad-bundle"));
        }
    }

    for root in roots {
        let candidate = root.join("CEMP.AutoCad.bundle");
        let valid = AUTOCAD_BUNDLE_FILES
            .iter()
            .all(|rel| candidate.join(rel).is_file());
        if valid {
            return Some(candidate);
        }
    }
    None
}

/// Synchronizes the packaged `CEMP.AutoCad.bundle` into the target Autodesk ApplicationPlugins directory.
pub fn sync_autocad_bundle_dir(
    src_bundle: &Path,
    dst_bundle: &Path,
) -> Result<BundleSyncOutcome, String> {
    for rel in AUTOCAD_BUNDLE_FILES {
        if !src_bundle.join(rel).is_file() {
            return Err(format!(
                "Packaged AutoCAD bundle missing required file: {}",
                src_bundle.join(rel).display()
            ));
        }
    }

    let existed_before = dst_bundle.join("PackageContents.xml").is_file();
    let mut changed = false;

    for rel in AUTOCAD_BUNDLE_FILES {
        let src = src_bundle.join(rel);
        let dst = dst_bundle.join(rel);
        let src_bytes = fs::read(&src).map_err(|e| {
            format!(
                "Failed reading packaged bundle file '{}': {e}",
                src.display()
            )
        })?;

        if let Ok(dst_bytes) = fs::read(&dst) {
            if dst_bytes == src_bytes {
                continue;
            }
        }

        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                format!(
                    "Failed creating AutoCAD bundle directory '{}': {e}",
                    parent.display()
                )
            })?;
        }
        fs::write(&dst, &src_bytes).map_err(|e| {
            format!(
                "Failed writing AutoCAD bundle file '{}' (close AutoCAD if it is currently running): {e}",
                dst.display()
            )
        })?;
        changed = true;
    }

    if !changed {
        Ok(BundleSyncOutcome::UpToDate)
    } else if existed_before {
        Ok(BundleSyncOutcome::Updated)
    } else {
        Ok(BundleSyncOutcome::Installed)
    }
}

/// Ensures `CEMP.AutoCad.bundle` is installed under `%APPDATA%\Autodesk\ApplicationPlugins` on Windows.
pub fn ensure_autocad_bundle_installed(paths: &DesktopPaths, logs: &DesktopLogStore) {
    #[cfg(target_os = "windows")]
    {
        let Some(src_bundle) = find_packaged_autocad_bundle(paths) else {
            return;
        };
        let Some(roaming_dir) = dirs::config_dir() else {
            return;
        };
        let dst_bundle = roaming_dir
            .join("Autodesk")
            .join("ApplicationPlugins")
            .join("CEMP.AutoCad.bundle");

        match sync_autocad_bundle_dir(&src_bundle, &dst_bundle) {
            Ok(BundleSyncOutcome::Installed) => {
                logs.push(
                    LogLevel::Info,
                    "autocad",
                    &format!(
                        "Installed CEMP AutoCAD plugin bundle to '{}'. Restart AutoCAD if it is currently open.",
                        dst_bundle.display()
                    ),
                    None,
                );
            }
            Ok(BundleSyncOutcome::Updated) => {
                logs.push(
                    LogLevel::Info,
                    "autocad",
                    &format!(
                        "Updated CEMP AutoCAD plugin bundle at '{}'. Restart AutoCAD if it is currently open.",
                        dst_bundle.display()
                    ),
                    None,
                );
            }
            Ok(BundleSyncOutcome::UpToDate) => {}
            Err(err) => {
                logs.push(
                    LogLevel::Warn,
                    "autocad",
                    "Could not install/update CEMP AutoCAD plugin bundle automatically.",
                    Some(err),
                );
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (paths, logs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn write_mock_bundle(root: &Path, plugin_bytes: &[u8]) {
        for rel in AUTOCAD_BUNDLE_FILES {
            let p = root.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            let content = if rel.ends_with("Plugin.dll") {
                plugin_bytes
            } else {
                b"mock-content"
            };
            fs::write(p, content).unwrap();
        }
    }

    #[test]
    fn sync_autocad_bundle_installs_skips_when_identical_and_updates_on_change() {
        let tmp = tempdir().unwrap();
        let src = tmp.path().join("src").join("CEMP.AutoCad.bundle");
        let dst = tmp.path().join("dst").join("CEMP.AutoCad.bundle");
        write_mock_bundle(&src, b"v1");

        assert_eq!(
            sync_autocad_bundle_dir(&src, &dst).unwrap(),
            BundleSyncOutcome::Installed
        );
        assert_eq!(
            sync_autocad_bundle_dir(&src, &dst).unwrap(),
            BundleSyncOutcome::UpToDate
        );

        write_mock_bundle(&src, b"v2");
        assert_eq!(
            sync_autocad_bundle_dir(&src, &dst).unwrap(),
            BundleSyncOutcome::Updated
        );
        assert_eq!(
            fs::read(dst.join("Contents/Win64/Cemp.AutoCad.Plugin.dll")).unwrap(),
            b"v2"
        );
    }
}
