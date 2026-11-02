//! Implementation of real, deterministic CEMP MCP tools.

use cemp_project::manifest::{ArtifactManifest, ManifestVerificationReport};
use cemp_project::{Project, UnitSystemPreset};
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::Path;

#[derive(Debug, Serialize, Deserialize)]
pub struct SystemInfoReport {
    pub os: String,
    pub arch: String,
    pub workspace_path: String,
    pub autocad_installed: bool,
    pub autocad_details: Option<String>,
    pub sap2000_installed: bool,
    pub sap2000_details: Option<String>,
    pub dotnet_runtimes_detected: bool,
    pub cemp_version: String,
    pub active_profiles: Vec<String>,
}

pub fn handle_system_info(workspace: &Path) -> SystemInfoReport {
    let autocad_path = Path::new(r"C:\Program Files\Autodesk\AutoCAD 2025\acad.exe");
    let autocad_installed = autocad_path.exists();
    let autocad_details = if autocad_installed {
        Some("AutoCAD 2025 detected at C:\\Program Files\\Autodesk\\AutoCAD 2025".to_string())
    } else {
        None
    };

    let sap_path = Path::new(r"C:\Program Files\Computers and Structures");
    let sap2000_installed = sap_path.exists();
    let sap2000_details = if sap2000_installed {
        Some("CSI software detected in Program Files".to_string())
    } else {
        Some("SAP2000 not detected on this machine. Mock/contract mode active.".to_string())
    };

    let dotnet_dir = Path::new(r"C:\Program Files\dotnet\shared\Microsoft.NETCore.App");
    let dotnet_runtimes_detected = dotnet_dir.exists();

    SystemInfoReport {
        os: env::consts::OS.to_string(),
        arch: env::consts::ARCH.to_string(),
        workspace_path: workspace.to_string_lossy().to_string(),
        autocad_installed,
        autocad_details,
        sap2000_installed,
        sap2000_details,
        dotnet_runtimes_detected,
        cemp_version: "0.1.0".to_string(),
        active_profiles: vec!["core".into(), "project".into(), "units".into()],
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ProjectInitResult {
    pub success: bool,
    pub project_id: String,
    pub project_name: String,
    pub revision: u64,
    pub unit_system: String,
    pub project_file: String,
    pub manifest_file: String,
    pub canonical_project_hash: String,
    pub canonical_manifest_hash: String,
}

pub fn handle_project_init(
    workspace: &Path,
    project_name: &str,
    unit_preset: Option<&str>,
) -> Result<ProjectInitResult, String> {
    let preset = match unit_preset.unwrap_or("SI_MM_N") {
        "SI_M_KN" => UnitSystemPreset::SiMKn,
        _ => UnitSystemPreset::SiMmN,
    };

    let project = Project::new(project_name, preset);
    let project_file_path = workspace.join("cemp_project.json");
    project
        .save_to_file(&project_file_path)
        .map_err(|e| format!("Failed to write project file: {e}"))?;

    let manifest = ArtifactManifest::new(&project.id, project.revision);
    let manifest_file_path = workspace.join("manifest.json");
    let manifest_json = serde_json::to_string_pretty(&manifest)
        .map_err(|e| format!("Failed to serialize manifest: {e}"))?;
    fs::write(&manifest_file_path, manifest_json)
        .map_err(|e| format!("Failed to write manifest file: {e}"))?;

    let canonical_project_hash = project.canonical_hash();
    let canonical_manifest_hash = manifest.canonical_hash();

    Ok(ProjectInitResult {
        success: true,
        project_id: project.id,
        project_name: project.name,
        revision: project.revision,
        unit_system: format!("{:?}", project.unit_system),
        project_file: "cemp_project.json".to_string(),
        manifest_file: "manifest.json".to_string(),
        canonical_project_hash,
        canonical_manifest_hash,
    })
}

pub fn handle_manifest_verify(
    workspace: &Path,
    manifest_file: Option<&str>,
) -> Result<ManifestVerificationReport, String> {
    let rel_file = manifest_file.unwrap_or("manifest.json");
    let safe_rel = cemp_project::manifest::sanitize_relative_path(rel_file)
        .map_err(|e| format!("Invalid manifest path: {e}"))?;

    let full_manifest_path = workspace.join(safe_rel);
    if !full_manifest_path.exists() {
        return Err(format!(
            "Manifest file '{}' does not exist in workspace",
            full_manifest_path.display()
        ));
    }

    let content = fs::read_to_string(&full_manifest_path)
        .map_err(|e| format!("Could not read manifest file: {e}"))?;
    let manifest: ArtifactManifest =
        serde_json::from_str(&content).map_err(|e| format!("Manifest parse error: {e}"))?;

    let report = manifest.verify_on_disk(workspace);
    Ok(report)
}
