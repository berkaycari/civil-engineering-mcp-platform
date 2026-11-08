//! Implementation of real, deterministic CEMP MCP tools.
//!
//! Provides platform-abstracted environment detection, atomic project initialization
//! with overwrite protection, and secure manifest verification.

use cemp_dxf::{
    DxfDrawingUnits, DxfImportOptions, DxfWorkflow, DxfWorkflowOptions, ImportPolicy,
    ManifestRegistrationStatus,
};
use cemp_project::manifest::{ArtifactManifest, ManifestVerificationReport};
use cemp_project::{Project, UnitSystemPreset};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static MANIFEST_TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub trait ManifestFileSystem {
    fn create_temp(&mut self, directory: &Path) -> Result<(PathBuf, Box<dyn Write>), String>;
    fn rename(&mut self, from: &Path, to: &Path) -> Result<(), String>;
    fn remove_file(&mut self, path: &Path) -> Result<(), String>;
}

struct StandardManifestFileSystem;

impl ManifestFileSystem for StandardManifestFileSystem {
    fn create_temp(&mut self, directory: &Path) -> Result<(PathBuf, Box<dyn Write>), String> {
        loop {
            let sequence = MANIFEST_TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = directory.join(format!(
                ".manifest.json.cemp-tmp-{}-{sequence}",
                std::process::id()
            ));
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(file) => return Ok((path, Box::new(file))),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    return Err(format!("manifest temporary file creation failed: {error}"))
                }
            }
        }
    }

    fn rename(&mut self, from: &Path, to: &Path) -> Result<(), String> {
        fs::rename(from, to).map_err(|error| format!("manifest rename failed: {error}"))
    }

    fn remove_file(&mut self, path: &Path) -> Result<(), String> {
        fs::remove_file(path).map_err(|error| format!("manifest cleanup failed: {error}"))
    }
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct DxfInspectParams {
    pub input_file: String,
    pub layer: Option<String>,
    pub policy: Option<String>,
    pub unit_override: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct DxfWorkflowParams {
    pub input_file: String,
    pub output_file: String,
    pub policy: Option<String>,
    pub unit_override: Option<String>,
    pub export_units: Option<String>,
    pub overwrite: Option<bool>,
}

fn parse_dxf_units(value: Option<&str>) -> Result<Option<DxfDrawingUnits>, String> {
    value
        .map(|raw| match raw.to_ascii_lowercase().as_str() {
            "unitless" => Ok(DxfDrawingUnits::Unitless),
            "inches" | "inch" => Ok(DxfDrawingUnits::Inches),
            "feet" | "foot" => Ok(DxfDrawingUnits::Feet),
            "millimeters" | "mm" => Ok(DxfDrawingUnits::Millimeters),
            "centimeters" | "cm" => Ok(DxfDrawingUnits::Centimeters),
            "meters" | "m" => Ok(DxfDrawingUnits::Meters),
            _ => Err(format!("unsupported DXF unit '{raw}'")),
        })
        .transpose()
}

fn parse_import_options(
    policy: Option<&str>,
    unit_override: Option<&str>,
) -> Result<DxfImportOptions, String> {
    let policy = match policy.unwrap_or("strict").to_ascii_lowercase().as_str() {
        "strict" => ImportPolicy::Strict,
        "permissive" => ImportPolicy::Permissive,
        value => return Err(format!("unsupported DXF import policy '{value}'")),
    };
    Ok(DxfImportOptions {
        policy,
        unit_override: parse_dxf_units(unit_override)?,
        ..DxfImportOptions::default()
    })
}

pub fn handle_dxf_inspect(
    workspace: &Path,
    params: &DxfInspectParams,
) -> Result<cemp_dxf::DxfInspectionReport, String> {
    let input = cemp_project::manifest::resolve_safe_workspace_path(workspace, &params.input_file)
        .map_err(|error| error.to_string())?;
    let options = parse_import_options(params.policy.as_deref(), params.unit_override.as_deref())?;
    DxfWorkflow::inspect(input, &options, params.layer.as_deref())
        .map_err(|error| error.to_string())
}

pub fn handle_dxf_workflow(
    workspace: &Path,
    params: &DxfWorkflowParams,
) -> Result<cemp_dxf::DxfWorkflowReport, String> {
    let mut filesystem = StandardManifestFileSystem;
    handle_dxf_workflow_with_manifest_filesystem(workspace, params, &mut filesystem)
}

pub fn handle_dxf_workflow_with_manifest_filesystem(
    workspace: &Path,
    params: &DxfWorkflowParams,
    filesystem: &mut dyn ManifestFileSystem,
) -> Result<cemp_dxf::DxfWorkflowReport, String> {
    let input = cemp_project::manifest::resolve_safe_workspace_path(workspace, &params.input_file)
        .map_err(|error| error.to_string())?;
    let output =
        cemp_project::manifest::resolve_safe_workspace_path(workspace, &params.output_file)
            .map_err(|error| error.to_string())?;
    if output.exists() && !params.overwrite.unwrap_or(false) {
        return Err(format!(
            "output file already exists; set overwrite=true to replace '{}'",
            params.output_file
        ));
    }
    let import = parse_import_options(params.policy.as_deref(), params.unit_override.as_deref())?;
    let export_units =
        parse_dxf_units(params.export_units.as_deref())?.unwrap_or(DxfDrawingUnits::Millimeters);
    let mut report = DxfWorkflow::execute(
        input,
        output,
        &DxfWorkflowOptions {
            import,
            export_units,
            ..DxfWorkflowOptions::default()
        },
    )
    .map_err(|error| error.to_string())?;
    report.manifest_registration =
        match register_verified_dxf_artifact(workspace, &params.output_file, filesystem) {
            Ok(status) => status,
            Err(reason) => ManifestRegistrationStatus::Failed { reason },
        };
    Ok(report)
}

fn register_verified_dxf_artifact(
    workspace: &Path,
    output_file: &str,
    filesystem: &mut dyn ManifestFileSystem,
) -> Result<ManifestRegistrationStatus, String> {
    let manifest_path = workspace.join("manifest.json");
    if !manifest_path.is_file() {
        return Ok(ManifestRegistrationStatus::NotAttempted);
    }
    let content = fs::read_to_string(&manifest_path)
        .map_err(|error| format!("could not read manifest: {error}"))?;
    let mut manifest: ArtifactManifest =
        serde_json::from_str(&content).map_err(|error| format!("manifest parse error: {error}"))?;
    manifest
        .add_artifact_from_file(
            workspace,
            output_file,
            cemp_project::manifest::ArtifactType::DrawingDxf,
        )
        .map_err(|error| format!("DXF artifact registration failed: {error}"))?;
    let updated = serde_json::to_string_pretty(&manifest)
        .map_err(|error| format!("manifest serialization failed: {error}"))?;
    let (temporary_path, mut file) = filesystem.create_temp(workspace)?;
    if let Err(error) = file.write_all(updated.as_bytes()) {
        let cleanup = filesystem.remove_file(&temporary_path);
        return Err(match cleanup {
            Ok(()) => format!("manifest temporary file write failed: {error}"),
            Err(cleanup_error) => format!(
                "manifest temporary file write failed: {error}; temporary artifact preserved at '{}'; cleanup failed: {cleanup_error}",
                temporary_path.display()
            ),
        });
    }
    drop(file);
    let (backup_path, backup_file) = match filesystem.create_temp(workspace) {
        Ok(value) => value,
        Err(error) => {
            return Err(match filesystem.remove_file(&temporary_path) {
                Ok(()) => error,
                Err(cleanup_error) => format!(
                    "{error}; temporary artifact preserved at '{}'; cleanup failed: {cleanup_error}",
                    temporary_path.display()
                ),
            });
        }
    };
    drop(backup_file);
    if let Err(error) = filesystem.remove_file(&backup_path) {
        return Err(match filesystem.remove_file(&temporary_path) {
            Ok(()) => error,
            Err(cleanup_error) => format!(
                "{error}; temporary artifact preserved at '{}'; cleanup failed: {cleanup_error}",
                temporary_path.display()
            ),
        });
    }
    if let Err(error) = filesystem.rename(&manifest_path, &backup_path) {
        return Err(match filesystem.remove_file(&temporary_path) {
            Ok(()) => error,
            Err(cleanup_error) => format!(
                "{error}; temporary artifact preserved at '{}'; cleanup failed: {cleanup_error}",
                temporary_path.display()
            ),
        });
    }
    if let Err(error) = filesystem.rename(&temporary_path, &manifest_path) {
        if let Err(restore_error) = filesystem.rename(&backup_path, &manifest_path) {
            return Err(format!(
                "manifest replacement failed: {error}; recovery artifact preserved at '{}'; temporary artifact preserved at '{}'; restoration failed: {restore_error}",
                backup_path.display(),
                temporary_path.display()
            ));
        }
        if let Err(cleanup_error) = filesystem.remove_file(&temporary_path) {
            return Err(format!(
                "manifest replacement failed; previous manifest restored; temporary artifact preserved at '{}'; cleanup failed: {cleanup_error}",
                temporary_path.display()
            ));
        }
        return Err(format!(
            "manifest replacement failed; previous manifest restored: {error}"
        ));
    }
    if let Err(error) = filesystem.remove_file(&backup_path) {
        return Err(format!(
            "manifest replacement succeeded but recovery artifact is preserved at '{}': {error}",
            backup_path.display()
        ));
    }
    Ok(ManifestRegistrationStatus::Succeeded)
}

// -----------------------------------------------------------------------------
// Environment & Software Detection Abstraction
// -----------------------------------------------------------------------------

pub trait EnvironmentDetector {
    fn os(&self) -> &str;
    fn arch(&self) -> &str;
    fn check_file_exists(&self, path: &Path) -> bool;
    fn check_dir_exists(&self, path: &Path) -> bool;
    fn read_dir_entries(&self, path: &Path) -> Vec<String>;
}

pub struct SystemEnvironment;

impl EnvironmentDetector for SystemEnvironment {
    fn os(&self) -> &str {
        env::consts::OS
    }
    fn arch(&self) -> &str {
        env::consts::ARCH
    }
    fn check_file_exists(&self, path: &Path) -> bool {
        path.is_file()
    }
    fn check_dir_exists(&self, path: &Path) -> bool {
        path.is_dir()
    }
    fn read_dir_entries(&self, path: &Path) -> Vec<String> {
        if let Ok(entries) = fs::read_dir(path) {
            entries
                .filter_map(|e| e.ok())
                .filter_map(|e| e.file_name().into_string().ok())
                .collect()
        } else {
            Vec::new()
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemInfoReport {
    pub os: String,
    pub arch: String,
    pub workspace_path: String,
    pub autocad_installed: bool,
    pub autocad_details: Option<String>,
    pub sap2000_installed: bool,
    pub sap2000_details: Option<String>,
    pub dotnet_runtime_installed: bool,
    pub dotnet_sdk_installed: bool,
    pub cemp_version: String,
    pub active_profiles: Vec<String>,
}

pub fn detect_system_info(env: &dyn EnvironmentDetector, workspace: &Path) -> SystemInfoReport {
    let os = env.os();
    let arch = env.arch();

    let (autocad_installed, autocad_details) = if os != "windows" {
        (
            false,
            Some(
                "Live AutoCAD integration is Windows-only. Headless DXF engine available."
                    .to_string(),
            ),
        )
    } else {
        detect_autocad_windows(env)
    };

    let (sap2000_installed, sap2000_details) = if os != "windows" {
        (
            false,
            Some("SAP2000 CSI OAPI worker is Windows-only.".to_string()),
        )
    } else {
        detect_sap2000_windows(env)
    };

    let (dotnet_runtime_installed, dotnet_sdk_installed) = detect_dotnet(env);

    SystemInfoReport {
        os: os.to_string(),
        arch: arch.to_string(),
        workspace_path: workspace.to_string_lossy().to_string(),
        autocad_installed,
        autocad_details,
        sap2000_installed,
        sap2000_details,
        dotnet_runtime_installed,
        dotnet_sdk_installed,
        cemp_version: "0.1.0".to_string(),
        active_profiles: vec!["core".into(), "project".into(), "units".into()],
    }
}

fn detect_autocad_windows(env: &dyn EnvironmentDetector) -> (bool, Option<String>) {
    let autodesk_dir = Path::new(r"C:\Program Files\Autodesk");
    if !env.check_dir_exists(autodesk_dir) {
        return (
            false,
            Some("Autodesk installation directory not found".into()),
        );
    }

    // Inspect only the Autodesk vendor directory and confirm each candidate by its executable.
    for version in env.read_dir_entries(autodesk_dir) {
        if !version.starts_with("AutoCAD") {
            continue;
        }
        let acad_exe = autodesk_dir.join(&version).join("acad.exe");
        if env.check_file_exists(&acad_exe) {
            return (
                true,
                Some(format!("{version} verified at {}", acad_exe.display())),
            );
        }
    }

    (
        false,
        Some("Autodesk directory present, but no verified acad.exe found".into()),
    )
}

fn detect_sap2000_windows(env: &dyn EnvironmentDetector) -> (bool, Option<String>) {
    // Crucial: Computers and Structures folder presence ALONE is NOT proof of SAP2000!
    // We search specifically for the actual SAP2000.exe binary.
    let csi_dirs = [
        Path::new(r"C:\Program Files\Computers and Structures"),
        Path::new(r"C:\Program Files (x86)\Computers and Structures"),
    ];

    for csi_dir in csi_dirs {
        if env.check_dir_exists(csi_dir) {
            let entries = env.read_dir_entries(csi_dir);
            for entry in entries {
                if entry.starts_with("SAP2000") {
                    let exe_path = csi_dir.join(&entry).join("SAP2000.exe");
                    if env.check_file_exists(&exe_path) {
                        return (
                            true,
                            Some(format!(
                                "SAP2000 executable verified at {}; CSI API/OAPI availability was not verified",
                                exe_path.display()
                            )),
                        );
                    }
                }
            }
        }
    }

    (
        false,
        Some("SAP2000 executable not detected. Mock/contract mode active.".into()),
    )
}

fn detect_dotnet(env: &dyn EnvironmentDetector) -> (bool, bool) {
    let dotnet_root = if env.os() == "windows" {
        PathBuf::from(r"C:\Program Files\dotnet")
    } else {
        PathBuf::from("/usr/share/dotnet")
    };

    let runtime_dir = dotnet_root.join("shared").join("Microsoft.NETCore.App");
    let has_runtime = env.check_dir_exists(&runtime_dir);

    let sdk_dir = dotnet_root.join("sdk");
    let has_sdk = if env.check_dir_exists(&sdk_dir) {
        !env.read_dir_entries(&sdk_dir).is_empty()
    } else {
        false
    };

    (has_runtime, has_sdk)
}

pub fn handle_system_info(workspace: &Path) -> SystemInfoReport {
    detect_system_info(&SystemEnvironment, workspace)
}

// -----------------------------------------------------------------------------
// Project Initialization & Manifest Verification Tools
// -----------------------------------------------------------------------------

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
    raw_name: &str,
    unit_preset_str: Option<&str>,
) -> Result<ProjectInitResult, String> {
    // 1. Validate unit preset explicitly - reject unknown presets
    let preset = match unit_preset_str {
        Some(str_val) => UnitSystemPreset::parse(str_val)
            .map_err(|e| format!("Unit preset validation failed: {e}"))?,
        None => UnitSystemPreset::SiMmN, // default when omitted
    };

    // 2. Atomic project creation with overwrite protection
    let (project, manifest) = Project::create_new_in_workspace(workspace, raw_name, preset)
        .map_err(|e| format!("Project creation failed: {e}"))?;

    let canonical_project_hash = project.canonical_hash();
    let canonical_manifest_hash = manifest.canonical_hash();

    Ok(ProjectInitResult {
        success: true,
        project_id: project.id,
        project_name: project.name,
        revision: project.revision,
        unit_system: project.unit_system.as_str().to_string(),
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
    let safe_path = cemp_project::manifest::resolve_safe_workspace_path(workspace, rel_file)
        .map_err(|e| format!("Invalid manifest path: {e}"))?;

    if !safe_path.exists() {
        return Err(format!(
            "Manifest file '{}' does not exist in workspace",
            safe_path.display()
        ));
    }

    let content =
        fs::read_to_string(&safe_path).map_err(|e| format!("Could not read manifest file: {e}"))?;
    let manifest: ArtifactManifest =
        serde_json::from_str(&content).map_err(|e| format!("Manifest parse error: {e}"))?;

    let report = manifest.verify_on_disk(workspace);
    Ok(report)
}
