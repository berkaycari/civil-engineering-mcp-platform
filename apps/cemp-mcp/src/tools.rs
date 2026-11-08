//! Implementation of real, deterministic CEMP MCP tools.
//!
//! Provides platform-abstracted environment detection, atomic project initialization
//! with overwrite protection, and secure manifest verification.

use cemp_dxf::{
    DxfDrawingUnits, DxfImportOptions, DxfWorkflow, DxfWorkflowOptions, ImportPolicy,
    ManifestRegistrationStatus,
};
use cemp_excel::{
    create_workbook, inspect_workbook, table_from_inspection, table_to_worksheet_spec, CellValue,
    WorkbookSpec, WorksheetSpec,
};
use cemp_project::manifest::{ArtifactManifest, ManifestVerificationReport};
use cemp_project::{Project, UnitSystemPreset};
use cemp_units::EngineeringTable;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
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

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ExcelInspectParams {
    /// Workspace-relative XLSX path.
    pub input_file: String,
    /// Maximum number of returned non-empty cells per worksheet.
    pub max_cells_per_sheet: Option<usize>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ExcelReadTableParams {
    /// Workspace-relative XLSX path.
    pub input_file: String,
    /// Optional CEMP worksheet name; defaults to the only managed worksheet.
    pub worksheet: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ExcelTablePreviewParams {
    /// Workspace-relative XLSX path. A missing file creates a new workbook.
    pub output_file: String,
    /// EngineeringTable worksheet; must match table.definition.worksheet.
    pub worksheet: String,
    pub table: EngineeringTable,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ExcelTableApplyParams {
    pub output_file: String,
    pub worksheet: String,
    pub table: EngineeringTable,
    /// Token returned by cemp_excel_table_preview.
    pub preview_token: String,
    /// Must be true. Apply is never implicit.
    pub approved: bool,
    pub expected_project_revision: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct ExcelTablePreview {
    pub preview_token: String,
    pub output_file: String,
    pub worksheet: String,
    pub operation: String,
    pub existing_sha256: Option<String>,
    pub project_id: Option<String>,
    pub project_revision: Option<u64>,
    pub rows_to_write: usize,
    pub columns_to_write: usize,
    pub changes_file: bool,
}

#[derive(Debug, Serialize)]
pub struct ExcelApplyReport {
    pub preview_token: String,
    pub output_file: String,
    pub worksheet: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub readback_verified: bool,
    pub manifest_registered: bool,
}

fn file_digest(path: &Path) -> Result<(String, u64), String> {
    let bytes =
        fs::read(path).map_err(|error| format!("could not read '{}': {error}", path.display()))?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    Ok((hex::encode(hasher.finalize()), bytes.len() as u64))
}

fn load_project_and_manifest(
    workspace: &Path,
) -> Result<(Option<Project>, Option<ArtifactManifest>), String> {
    let project = match fs::read_to_string(workspace.join("cemp_project.json")) {
        Ok(content) => Some(
            serde_json::from_str::<Project>(&content)
                .map_err(|error| format!("project parse error: {error}"))?,
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("could not read project: {error}")),
    };
    let manifest = match fs::read_to_string(workspace.join("manifest.json")) {
        Ok(content) => Some(
            serde_json::from_str::<ArtifactManifest>(&content)
                .map_err(|error| format!("manifest parse error: {error}"))?,
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("could not read manifest: {error}")),
    };
    if let (Some(project), Some(manifest)) = (&project, &manifest) {
        if project.id != manifest.project_id || project.revision != manifest.project_revision {
            return Err("project and manifest identity/revision do not match".into());
        }
    }
    Ok((project, manifest))
}

type ExcelTargetContext = (
    PathBuf,
    Option<Project>,
    Option<ArtifactManifest>,
    Option<String>,
);

fn validate_table_request(
    workspace: &Path,
    output_file: &str,
    worksheet: &str,
    table: &EngineeringTable,
) -> Result<ExcelTargetContext, String> {
    let output = cemp_project::manifest::resolve_safe_workspace_path(workspace, output_file)
        .map_err(|error| error.to_string())?;
    if !output_file.to_ascii_lowercase().ends_with(".xlsx") {
        return Err(
            "only .xlsx output files are supported; .xlsm and other formats are rejected".into(),
        );
    }
    if worksheet != table.definition.worksheet {
        return Err("worksheet must match table.definition.worksheet".into());
    }
    let diagnostics = table.validate();
    if !diagnostics.is_empty() {
        return Err(format!(
            "table validation failed: {}",
            diagnostics
                .iter()
                .map(|d| d.message.as_str())
                .collect::<Vec<_>>()
                .join("; ")
        ));
    }
    let (project, manifest) = load_project_and_manifest(workspace)?;
    if let Some(provenance) = &table.definition.provenance {
        if let Some(project) = &project {
            if provenance.project_id.as_deref() != Some(project.id.as_str())
                || provenance.project_revision != Some(project.revision)
            {
                return Err("table provenance does not match the current project".into());
            }
        }
    }
    let existing_hash = if output.is_file() {
        Some(file_digest(&output)?.0)
    } else {
        None
    };
    Ok((output, project, manifest, existing_hash))
}

fn preview_token(
    output_file: &str,
    worksheet: &str,
    table: &EngineeringTable,
    existing_sha256: Option<&str>,
    project_id: Option<&str>,
    project_revision: Option<u64>,
) -> Result<String, String> {
    let value = (
        "cemp_excel_table_preview_v1",
        output_file,
        worksheet,
        table,
        existing_sha256,
        project_id,
        project_revision,
    );
    let bytes = serde_json::to_vec(&value)
        .map_err(|error| format!("preview serialization failed: {error}"))?;
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    Ok(hex::encode(hasher.finalize()))
}

pub fn handle_excel_inspect(
    workspace: &Path,
    params: &ExcelInspectParams,
) -> Result<cemp_excel::WorkbookInspection, String> {
    let input = cemp_project::manifest::resolve_safe_workspace_path(workspace, &params.input_file)
        .map_err(|error| error.to_string())?;
    let mut report = inspect_workbook(&input).map_err(|error| error.to_string())?;
    let limit = params.max_cells_per_sheet.unwrap_or(10_000);
    if limit == 0 {
        return Err("max_cells_per_sheet must be greater than zero".into());
    }
    for sheet in &mut report.worksheets {
        if sheet.cells.len() > limit {
            sheet.cells.truncate(limit);
        }
    }
    Ok(report)
}

pub fn handle_excel_read_table(
    workspace: &Path,
    params: &ExcelReadTableParams,
) -> Result<EngineeringTable, String> {
    let input = cemp_project::manifest::resolve_safe_workspace_path(workspace, &params.input_file)
        .map_err(|error| error.to_string())?;
    let report = inspect_workbook(&input).map_err(|error| error.to_string())?;
    let candidates = report.worksheets.iter().filter(|sheet| {
        sheet
            .cells
            .iter()
            .any(|cell| matches!(&cell.value, CellValue::Text(value) if value == "__cemp_metadata"))
    });
    let sheet = if let Some(name) = params.worksheet.as_deref() {
        report
            .worksheets
            .iter()
            .find(|sheet| sheet.name == name)
            .ok_or_else(|| format!("worksheet '{name}' was not found"))?
    } else {
        let mut candidates = candidates;
        let first = candidates
            .next()
            .ok_or_else(|| "no CEMP metadata worksheet found".to_string())?;
        if candidates.next().is_some() {
            return Err("multiple CEMP worksheets found; specify worksheet".into());
        }
        first
    };
    table_from_inspection(sheet).map_err(|error| error.to_string())
}

pub fn handle_excel_table_preview(
    workspace: &Path,
    params: &ExcelTablePreviewParams,
) -> Result<ExcelTablePreview, String> {
    let (_, project, manifest, existing_sha256) = validate_table_request(
        workspace,
        &params.output_file,
        &params.worksheet,
        &params.table,
    )?;
    let project_id = project
        .as_ref()
        .map(|value| value.id.clone())
        .or_else(|| manifest.as_ref().map(|value| value.project_id.clone()));
    let project_revision = project
        .as_ref()
        .map(|value| value.revision)
        .or_else(|| manifest.as_ref().map(|value| value.project_revision));
    let token = preview_token(
        &params.output_file,
        &params.worksheet,
        &params.table,
        existing_sha256.as_deref(),
        project_id.as_deref(),
        project_revision,
    )?;
    Ok(ExcelTablePreview {
        preview_token: token,
        output_file: params.output_file.clone(),
        worksheet: params.worksheet.clone(),
        operation: if existing_sha256.is_some() {
            "update".into()
        } else {
            "create".into()
        },
        existing_sha256,
        project_id,
        project_revision,
        rows_to_write: params.table.rows.len(),
        columns_to_write: params.table.definition.columns.len(),
        changes_file: true,
    })
}

fn reserve_temp_path(directory: &Path, label: &str) -> Result<PathBuf, String> {
    loop {
        let sequence = MANIFEST_TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = directory.join(format!(
            ".{label}.cemp-tmp-{}-{sequence}",
            std::process::id()
        ));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(file) => {
                drop(file);
                fs::remove_file(&path)
                    .map_err(|error| format!("temporary path cleanup failed: {error}"))?;
                return Ok(path);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("could not reserve temporary path: {error}")),
        }
    }
}

fn worksheet_to_spec(sheet: &cemp_excel::WorksheetInspection) -> Result<WorksheetSpec, String> {
    let mut rows = vec![vec![CellValue::Empty; sheet.column_count]; sheet.row_count];
    for cell in &sheet.cells {
        if matches!(cell.value, CellValue::Error(_)) {
            return Err(format!(
                "worksheet '{}' contains formula/error cells; preserving unsupported workbook behavior is unsafe",
                sheet.name
            ));
        }
        rows[cell.row][cell.column] = cell.value.clone();
    }
    Ok(WorksheetSpec {
        name: sheet.name.clone(),
        rows,
    })
}

fn build_workbook_spec(
    output: &Path,
    worksheet: &str,
    table: &EngineeringTable,
) -> Result<WorkbookSpec, String> {
    if !output.exists() {
        return Ok(WorkbookSpec {
            worksheets: vec![table_to_worksheet_spec(table).map_err(|error| error.to_string())?],
        });
    }
    let inspection = inspect_workbook(output).map_err(|error| error.to_string())?;
    let replacement = table_to_worksheet_spec(table).map_err(|error| error.to_string())?;
    let mut found = false;
    let mut worksheets = Vec::with_capacity(inspection.worksheets.len() + 1);
    for sheet in &inspection.worksheets {
        if sheet.name == worksheet {
            table_from_inspection(sheet)
                .map_err(|error| format!("existing worksheet is not CEMP-managed: {error}"))?;
            worksheets.push(replacement.clone());
            found = true;
        } else {
            worksheets.push(worksheet_to_spec(sheet)?);
        }
    }
    if !found {
        worksheets.push(replacement);
    }
    Ok(WorkbookSpec { worksheets })
}

fn write_manifest_atomically(workspace: &Path, manifest: &ArtifactManifest) -> Result<(), String> {
    let manifest_path = workspace.join("manifest.json");
    let temporary_path = reserve_temp_path(workspace, "manifest")?;
    let content = serde_json::to_string_pretty(manifest)
        .map_err(|error| format!("manifest serialization failed: {error}"))?;
    if let Err(error) = fs::write(&temporary_path, content) {
        let _ = fs::remove_file(&temporary_path);
        return Err(format!("manifest temporary write failed: {error}"));
    }
    let backup_path = reserve_temp_path(workspace, "manifest-backup")?;
    fs::rename(&manifest_path, &backup_path)
        .map_err(|error| format!("manifest backup failed: {error}"))?;
    if let Err(error) = fs::rename(&temporary_path, &manifest_path) {
        let _ = fs::remove_file(&temporary_path);
        let _ = fs::rename(&backup_path, &manifest_path);
        return Err(format!("manifest replacement failed: {error}"));
    }
    let _ = fs::remove_file(backup_path);
    Ok(())
}

pub fn handle_excel_table_apply(
    workspace: &Path,
    params: &ExcelTableApplyParams,
) -> Result<ExcelApplyReport, String> {
    if !params.approved {
        return Err("apply requires explicit approved=true after reviewing the preview".into());
    }
    let (output, project, manifest, existing_sha256) = validate_table_request(
        workspace,
        &params.output_file,
        &params.worksheet,
        &params.table,
    )?;
    let project_id = project
        .as_ref()
        .map(|value| value.id.as_str())
        .or_else(|| manifest.as_ref().map(|value| value.project_id.as_str()));
    let project_revision = project
        .as_ref()
        .map(|value| value.revision)
        .or_else(|| manifest.as_ref().map(|value| value.project_revision));
    if let Some(expected) = params.expected_project_revision {
        if project_revision != Some(expected) {
            return Err(format!(
                "project revision precondition failed: expected {expected}, current {:?}",
                project_revision
            ));
        }
    }
    let expected_token = preview_token(
        &params.output_file,
        &params.worksheet,
        &params.table,
        existing_sha256.as_deref(),
        project_id,
        project_revision,
    )?;
    if expected_token != params.preview_token {
        return Err("preview token is invalid or the target/project changed since preview".into());
    }

    let spec = build_workbook_spec(&output, &params.worksheet, &params.table)?;
    let directory = output
        .parent()
        .ok_or_else(|| "output path has no parent directory".to_string())?;
    let temporary_path = reserve_temp_path(directory, "workbook")?;
    if let Err(error) = create_workbook(&temporary_path, &spec) {
        let _ = fs::remove_file(&temporary_path);
        return Err(error.to_string());
    }
    let readback = inspect_workbook(&temporary_path).map_err(|error| error.to_string())?;
    let readback_sheet = readback
        .worksheets
        .iter()
        .find(|sheet| sheet.name == params.worksheet)
        .ok_or_else(|| "generated workbook is missing the target worksheet".to_string())?;
    let imported = table_from_inspection(readback_sheet).map_err(|error| error.to_string())?;
    if imported != params.table {
        let _ = fs::remove_file(&temporary_path);
        return Err("generated workbook failed semantic table readback verification".into());
    }

    let backup = if output.exists() {
        let backup = reserve_temp_path(directory, "workbook-backup")?;
        fs::rename(&output, &backup).map_err(|error| {
            let _ = fs::remove_file(&temporary_path);
            format!("could not protect existing workbook before replacement: {error}")
        })?;
        Some(backup)
    } else {
        None
    };
    if let Err(error) = fs::rename(&temporary_path, &output) {
        if let Some(backup) = &backup {
            let _ = fs::rename(backup, &output);
        }
        let _ = fs::remove_file(&temporary_path);
        return Err(format!("workbook replacement failed: {error}"));
    }

    let mut registered = false;
    if let Some(mut manifest) = manifest {
        if let Err(error) = manifest.add_artifact_from_file(
            workspace,
            &params.output_file,
            cemp_project::manifest::ArtifactType::ScheduleXlsx,
        ) {
            let _ = fs::remove_file(&output);
            if let Some(backup) = &backup {
                let _ = fs::rename(backup, &output);
            }
            return Err(format!(
                "manifest registration failed; workbook restored: {error}"
            ));
        }
        if let Err(error) = write_manifest_atomically(workspace, &manifest) {
            let _ = fs::remove_file(&output);
            if let Some(backup) = &backup {
                let _ = fs::rename(backup, &output);
            }
            return Err(format!(
                "manifest registration failed; workbook restored: {error}"
            ));
        }
        registered = true;
    }
    if let Some(backup) = backup {
        let _ = fs::remove_file(backup);
    }
    let (sha256, size_bytes) = file_digest(&output)?;
    Ok(ExcelApplyReport {
        preview_token: params.preview_token.clone(),
        output_file: params.output_file.clone(),
        worksheet: params.worksheet.clone(),
        sha256,
        size_bytes,
        readback_verified: true,
        manifest_registered: registered,
    })
}

#[cfg(test)]
mod excel_tests {
    use super::*;
    use cemp_units::{
        TableCell, TableCellValue, TableColumn, TableDataType, TableDefinition, TableRow,
    };

    fn table() -> EngineeringTable {
        EngineeringTable {
            definition: TableDefinition {
                id: "schedule".into(),
                name: "Schedule".into(),
                worksheet: "Schedule".into(),
                columns: vec![TableColumn {
                    id: "count".into(),
                    name: "Count".into(),
                    data_type: TableDataType::Integer,
                    required: true,
                }],
                provenance: None,
            },
            rows: vec![TableRow {
                id: "R-1".into(),
                cells: vec![TableCell {
                    value: TableCellValue::Integer(3),
                    source: None,
                }],
            }],
        }
    }

    #[test]
    fn preview_is_read_only_and_apply_requires_token_and_approval() {
        let directory = tempfile::tempdir().unwrap();
        let params = ExcelTablePreviewParams {
            output_file: "schedule.xlsx".into(),
            worksheet: "Schedule".into(),
            table: table(),
        };
        let preview = handle_excel_table_preview(directory.path(), &params).unwrap();
        assert!(!directory.path().join("schedule.xlsx").exists());
        let denied = handle_excel_table_apply(
            directory.path(),
            &ExcelTableApplyParams {
                output_file: params.output_file.clone(),
                worksheet: params.worksheet.clone(),
                table: params.table.clone(),
                preview_token: preview.preview_token.clone(),
                approved: false,
                expected_project_revision: None,
            },
        );
        assert!(denied.unwrap_err().contains("approved=true"));
        let applied = handle_excel_table_apply(
            directory.path(),
            &ExcelTableApplyParams {
                output_file: params.output_file,
                worksheet: params.worksheet,
                table: params.table,
                preview_token: preview.preview_token,
                approved: true,
                expected_project_revision: None,
            },
        )
        .unwrap();
        assert!(applied.readback_verified);
        let inspection = handle_excel_inspect(
            directory.path(),
            &ExcelInspectParams {
                input_file: "schedule.xlsx".into(),
                max_cells_per_sheet: Some(100),
            },
        )
        .unwrap();
        assert_eq!(inspection.worksheets.len(), 1);
        let imported = handle_excel_read_table(
            directory.path(),
            &ExcelReadTableParams {
                input_file: "schedule.xlsx".into(),
                worksheet: Some("Schedule".into()),
            },
        )
        .unwrap();
        assert_eq!(imported, table());
    }

    #[test]
    fn apply_rejects_changed_target_after_preview() {
        let directory = tempfile::tempdir().unwrap();
        let params = ExcelTablePreviewParams {
            output_file: "schedule.xlsx".into(),
            worksheet: "Schedule".into(),
            table: table(),
        };
        let preview = handle_excel_table_preview(directory.path(), &params).unwrap();
        fs::write(directory.path().join("schedule.xlsx"), b"changed").unwrap();
        let error = handle_excel_table_apply(
            directory.path(),
            &ExcelTableApplyParams {
                output_file: params.output_file,
                worksheet: params.worksheet,
                table: params.table,
                preview_token: preview.preview_token,
                approved: true,
                expected_project_revision: None,
            },
        )
        .unwrap_err();
        assert!(error.contains("preview token"));
    }
}
