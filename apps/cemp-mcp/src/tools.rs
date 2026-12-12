//! Implementation of real, deterministic CEMP MCP tools.
//!
//! Provides platform-abstracted environment detection, atomic project initialization
//! with overwrite protection, and secure manifest verification.

use crate::workflows::dxf_quantity::{
    apply_dxf_quantity_with_filesystem, preview_dxf_quantity, DxfQuantityApplyReport,
    DxfQuantityApplyRequest, DxfQuantityPreview, DxfQuantityRequest, ExpectedQuantityTotalInput,
    LayerTakeoffRecipe, ToleranceConfig,
};
use cemp_dxf::{
    DxfDrawingUnits, DxfImportOptions, DxfWorkflow, DxfWorkflowOptions, ImportPolicy,
    ManifestRegistrationStatus,
};
use cemp_excel::{
    assess_workbook_preservation, inspect_workbook, table_from_inspection, table_to_worksheet_spec,
    CellValue, GeometryMeasurementKind, MeasurementPolicy, WorkbookSpec,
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
static EXCEL_TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub struct WorkbookLockGuard {
    _advisory_lock: cemp_project::AdvisoryFileLockGuard,
}

pub fn acquire_workbook_lock(path: &Path) -> Result<WorkbookLockGuard, String> {
    let key = if path.exists() {
        path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
    } else if let Some(parent) = path.parent().and_then(|p| p.canonicalize().ok()) {
        parent.join(path.file_name().unwrap_or_default())
    } else {
        path.to_path_buf()
    };

    let lock_dir = std::env::temp_dir().join("cemp-workbook-locks");
    let key_digest = hex::encode(Sha256::digest(key.to_string_lossy().as_bytes()));
    let lock_file_path = lock_dir.join(format!("{key_digest}.lock"));
    let advisory_lock =
        cemp_project::acquire_advisory_lock(&lock_file_path, std::time::Duration::ZERO).map_err(
            |err| {
                if err.contains("Timed out") || err.contains("WouldBlock") {
                    format!(
                        "target workbook '{}' is currently locked by another in-progress operation",
                        path.display()
                    )
                } else {
                    format!("failed to acquire OS workbook advisory lock: {err}")
                }
            },
        )?;

    Ok(WorkbookLockGuard {
        _advisory_lock: advisory_lock,
    })
}

pub trait ExcelFileSystem {
    fn create_temp(
        &mut self,
        directory: &Path,
        prefix: &str,
    ) -> Result<(PathBuf, Box<dyn Write>), String>;
    fn backup_file(&mut self, source: &Path, prefix: &str) -> Result<PathBuf, String>;
    fn rename(&mut self, from: &Path, to: &Path) -> Result<(), String>;
    fn remove_file(&mut self, path: &Path) -> Result<(), String>;
    fn inspect_workbook(&self, path: &Path) -> Result<cemp_excel::WorkbookInspection, String>;
    fn assess_preservation(
        &self,
        path: &Path,
    ) -> Result<cemp_excel::WorkbookPreservationReport, String>;
    fn create_workbook_bytes(&self, spec: &WorkbookSpec) -> Result<Vec<u8>, String>;
    fn file_digest(&self, path: &Path) -> Result<(String, u64), String> {
        file_digest(path)
    }
}

#[derive(Default)]
pub struct StandardExcelFileSystem;

impl ExcelFileSystem for StandardExcelFileSystem {
    fn create_temp(
        &mut self,
        directory: &Path,
        prefix: &str,
    ) -> Result<(PathBuf, Box<dyn Write>), String> {
        loop {
            let sequence = EXCEL_TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = directory.join(format!(
                ".{prefix}.cemp-tmp-{}-{sequence}",
                std::process::id()
            ));
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(file) => return Ok((path, Box::new(file))),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(format!("temporary file creation failed: {error}")),
            }
        }
    }

    fn backup_file(&mut self, source: &Path, prefix: &str) -> Result<PathBuf, String> {
        let directory = source
            .parent()
            .ok_or_else(|| "source path has no parent directory".to_string())?;
        let file_stem = source
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("file");
        let ext = source
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| format!(".{e}"))
            .unwrap_or_default();

        for _ in 0..100 {
            let sequence = EXCEL_TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let nonce = uuid::Uuid::new_v4();
            let backup_path = directory.join(format!(
                ".{file_stem}.{prefix}-{}-{sequence}-{nonce}{ext}",
                std::process::id()
            ));

            if backup_path.exists() {
                continue;
            }

            match fs::rename(source, &backup_path) {
                Ok(()) => return Ok(backup_path),
                Err(error) => {
                    if backup_path.exists() {
                        continue;
                    }
                    return Err(format!(
                        "failed to move target to backup '{}': {error}",
                        backup_path.display()
                    ));
                }
            }
        }
        Err("failed to reserve collision-free backup path after 100 attempts".into())
    }

    fn rename(&mut self, from: &Path, to: &Path) -> Result<(), String> {
        fs::rename(from, to).map_err(|error| format!("filesystem rename failed: {error}"))
    }

    fn remove_file(&mut self, path: &Path) -> Result<(), String> {
        fs::remove_file(path).map_err(|error| format!("filesystem cleanup failed: {error}"))
    }

    fn inspect_workbook(&self, path: &Path) -> Result<cemp_excel::WorkbookInspection, String> {
        inspect_workbook(path).map_err(|error| error.to_string())
    }

    fn assess_preservation(
        &self,
        path: &Path,
    ) -> Result<cemp_excel::WorkbookPreservationReport, String> {
        assess_workbook_preservation(path).map_err(|error| error.to_string())
    }

    fn create_workbook_bytes(&self, spec: &WorkbookSpec) -> Result<Vec<u8>, String> {
        cemp_excel::workbook_to_buffer(spec).map_err(|error| error.to_string())
    }
}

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
#[serde(deny_unknown_fields)]
pub struct DxfInspectParams {
    pub input_file: String,
    pub layer: Option<String>,
    pub policy: Option<String>,
    pub unit_override: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DxfWorkflowParams {
    pub input_file: String,
    pub output_file: String,
    pub policy: Option<String>,
    pub unit_override: Option<String>,
    pub export_units: Option<String>,
    pub overwrite: Option<bool>,
}

pub(crate) fn parse_dxf_units(value: Option<&str>) -> Result<Option<DxfDrawingUnits>, String> {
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
    let _manifest_lock = cemp_project::acquire_advisory_lock(
        &workspace.join(".cemp").join("manifest.lock"),
        std::time::Duration::from_secs(5),
    )?;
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
    if let Err(error) = file
        .write_all(updated.as_bytes())
        .and_then(|()| file.flush())
    {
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

    /// Candidate Windows drive roots to probe cleanly (`C:\`..`Z:\`).
    /// Mock detectors inherit all ASCII fixed drive letters without boilerplate.
    fn windows_drive_roots(&self) -> Vec<PathBuf> {
        if self.os() != "windows" {
            return Vec::new();
        }
        ('C'..='Z')
            .map(|letter| PathBuf::from(format!("{letter}:\\")))
            .collect()
    }

    /// Reads a non-empty environment variable if configured on the detector.
    fn env_var(&self, _name: &str) -> Option<String> {
        None
    }

    /// Reads the registered SAP2000 executable path from Windows COM Registry (`LocalServer32`), if present.
    fn windows_registry_sap2000_exe(&self) -> Option<PathBuf> {
        None
    }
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
    fn windows_drive_roots(&self) -> Vec<PathBuf> {
        if env::consts::OS != "windows" {
            return Vec::new();
        }
        ('C'..='Z')
            .map(|letter| PathBuf::from(format!("{letter}:\\")))
            .filter(|root| root.is_dir())
            .collect()
    }
    fn env_var(&self, name: &str) -> Option<String> {
        env::var(name).ok().filter(|v| !v.trim().is_empty())
    }
    fn windows_registry_sap2000_exe(&self) -> Option<PathBuf> {
        #[cfg(windows)]
        {
            let mut cmd = std::process::Command::new("reg.exe");
            cmd.args([
                "query",
                r"HKCR\CLSID\{B6B21850-FB75-41DE-85EC-BC9DBEC69BD3}\LocalServer32",
                "/ve",
            ]);
            cemp_adapter_api::prepare_std_command(&mut cmd);
            let output = cmd.output().ok()?;
            if !output.status.success() {
                return None;
            }
            let stdout = String::from_utf8_lossy(&output.stdout);
            parse_reg_query_local_server_exe(&stdout)
        }
        #[cfg(not(windows))]
        {
            None
        }
    }
}

/// Parses `reg.exe query ... /ve` stdout for a `REG_SZ` executable path (quoted or unquoted).
pub fn parse_reg_query_local_server_exe(stdout: &str) -> Option<PathBuf> {
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some(pos) = trimmed.find("REG_SZ") {
            let value = trimmed[pos + "REG_SZ".len()..]
                .trim()
                .trim_matches('"')
                .trim();
            if !value.is_empty() {
                return Some(PathBuf::from(value));
            }
        }
    }
    None
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemInfoReport {
    /// Process-local configuration only. No credentials or fingerprints are exposed.
    #[serde(default)]
    pub approval_signing_available: bool,
    pub os: String,
    pub arch: String,
    pub workspace_path: String,
    pub autocad_installed: bool,
    pub autocad_details: Option<String>,
    #[serde(default)]
    pub rfem_installed: bool,
    #[serde(default)]
    pub rfem_details: Option<String>,
    #[serde(default)]
    pub excel_installed: bool,
    #[serde(default)]
    pub excel_details: Option<String>,
    #[serde(default)]
    pub primavera_installed: bool,
    #[serde(default)]
    pub primavera_details: Option<String>,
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

    let (rfem_installed, rfem_details) = if os != "windows" {
        (
            false,
            Some("Dlubal RFEM 6 worker is Windows-only.".to_string()),
        )
    } else {
        detect_rfem_windows(env)
    };

    let (excel_installed, excel_details) = if os != "windows" {
        (
            false,
            Some(
                "Desktop Excel executable detection is Windows-only. Headless OOXML engine active."
                    .to_string(),
            ),
        )
    } else {
        detect_excel_windows(env)
    };

    let (primavera_installed, primavera_details) = if os != "windows" {
        (
            false,
            Some(
                "Primavera P6 Professional desktop client is Windows-only. XER/XML parser active."
                    .to_string(),
            ),
        )
    } else {
        detect_primavera_windows(env)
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
        approval_signing_available: cemp_project::security::get_approval_signing_key().is_ok(),
        os: os.to_string(),
        arch: arch.to_string(),
        workspace_path: workspace.to_string_lossy().to_string(),
        autocad_installed,
        autocad_details,
        rfem_installed,
        rfem_details,
        excel_installed,
        excel_details,
        primavera_installed,
        primavera_details,
        sap2000_installed,
        sap2000_details,
        dotnet_runtime_installed,
        dotnet_sdk_installed,
        cemp_version: env!("CARGO_PKG_VERSION").to_string(),
        active_profiles: vec!["core".into(), "project".into(), "units".into()],
    }
}

pub(crate) fn detect_autocad_executable_windows(
    env: &dyn EnvironmentDetector,
) -> (bool, Option<PathBuf>, Option<String>) {
    if let Some(exe_override) = env.env_var("CEMP_AUTOCAD_EXE") {
        let acad_exe = PathBuf::from(exe_override.trim());
        if env.check_file_exists(&acad_exe) {
            return (
                true,
                Some(acad_exe.clone()),
                Some(format!(
                    "AutoCAD (CEMP_AUTOCAD_EXE) verified at {}",
                    acad_exe.display()
                )),
            );
        }
    }

    for var in [
        "CEMP_AUTOCAD_INSTALL_DIR",
        "AUTOCAD_INSTALL_DIR",
        "AUTOCAD_DIR",
    ] {
        if let Some(dir_str) = env.env_var(var) {
            let acad_exe = PathBuf::from(dir_str.trim()).join("acad.exe");
            if env.check_file_exists(&acad_exe) {
                return (
                    true,
                    Some(acad_exe.clone()),
                    Some(format!(
                        "AutoCAD ({var}) verified at {}",
                        acad_exe.display()
                    )),
                );
            }
        }
    }

    let mut found_vendor_dir = false;
    for drive in env.windows_drive_roots() {
        let vendor_roots = [
            drive.join("Program Files").join("Autodesk"),
            drive.join("Program Files (x86)").join("Autodesk"),
            drive.join("Autocad"),
            drive.join("Autodesk"),
        ];

        for vendor_dir in vendor_roots {
            if !env.check_dir_exists(&vendor_dir) {
                continue;
            }
            found_vendor_dir = true;

            let direct_exe = vendor_dir.join("acad.exe");
            if env.check_file_exists(&direct_exe) {
                return (
                    true,
                    Some(direct_exe.clone()),
                    Some(format!("AutoCAD verified at {}", direct_exe.display())),
                );
            }

            let mut entries = env.read_dir_entries(&vendor_dir);
            entries.sort();
            entries.reverse();
            for version in entries {
                if !version.starts_with("AutoCAD") {
                    continue;
                }
                let acad_exe = vendor_dir.join(&version).join("acad.exe");
                if env.check_file_exists(&acad_exe) {
                    let hint = if version.contains("2027") {
                        format!("{version} (R26.0) verified at {}", acad_exe.display())
                    } else {
                        format!("{version} verified at {}", acad_exe.display())
                    };
                    return (true, Some(acad_exe), Some(hint));
                }
            }
        }
    }

    if found_vendor_dir {
        (
            false,
            None,
            Some("Autodesk directory present, but no verified acad.exe found".into()),
        )
    } else {
        (
            false,
            None,
            Some("Autodesk installation directory not found".into()),
        )
    }
}

fn detect_autocad_windows(env: &dyn EnvironmentDetector) -> (bool, Option<String>) {
    let (installed, _exe, details) = detect_autocad_executable_windows(env);
    (installed, details)
}

fn detect_rfem_windows(env: &dyn EnvironmentDetector) -> (bool, Option<String>) {
    if let Some(exe_override) = env.env_var("CEMP_RFEM_EXE") {
        let exe = PathBuf::from(exe_override.trim());
        if env.check_file_exists(&exe) {
            return (
                true,
                Some(format!(
                    "RFEM 6 (CEMP_RFEM_EXE) verified at {}",
                    exe.display()
                )),
            );
        }
    }

    if let Some(dir_override) = env.env_var("CEMP_RFEM_INSTALL_DIR") {
        let base = PathBuf::from(dir_override.trim());
        for exe in [base.join("bin").join("RFEM6.exe"), base.join("RFEM6.exe")] {
            if env.check_file_exists(&exe) {
                return (
                    true,
                    Some(format!(
                        "RFEM 6 (CEMP_RFEM_INSTALL_DIR) verified at {}",
                        exe.display()
                    )),
                );
            }
        }
    }

    for drive in env.windows_drive_roots() {
        let vendor_roots = [
            drive.join("Dlubal"),
            drive.join("Program Files").join("Dlubal"),
            drive.join("Program Files (x86)").join("Dlubal"),
        ];
        for vendor_dir in vendor_roots {
            if !env.check_dir_exists(&vendor_dir) {
                continue;
            }
            let mut entries = env.read_dir_entries(&vendor_dir);
            entries.sort();
            entries.reverse();
            for entry in entries {
                if !entry.starts_with("RFEM") {
                    continue;
                }
                for exe in [
                    vendor_dir.join(&entry).join("bin").join("RFEM6.exe"),
                    vendor_dir.join(&entry).join("RFEM6.exe"),
                ] {
                    if env.check_file_exists(&exe) {
                        return (true, Some(format!("{entry} verified at {}", exe.display())));
                    }
                }
            }
        }
    }

    (
        false,
        Some("Dlubal RFEM 6 executable (RFEM6.exe) not detected.".into()),
    )
}

fn detect_excel_windows(env: &dyn EnvironmentDetector) -> (bool, Option<String>) {
    if let Some(exe_override) = env.env_var("CEMP_EXCEL_EXE") {
        let exe = PathBuf::from(exe_override.trim());
        if env.check_file_exists(&exe) {
            return (
                true,
                Some(format!(
                    "Microsoft Excel (CEMP_EXCEL_EXE) verified at {}",
                    exe.display()
                )),
            );
        }
    }

    for drive in env.windows_drive_roots() {
        let candidates = [
            drive
                .join("Program Files")
                .join("Microsoft Office")
                .join("root")
                .join("Office16")
                .join("EXCEL.EXE"),
            drive
                .join("Program Files (x86)")
                .join("Microsoft Office")
                .join("root")
                .join("Office16")
                .join("EXCEL.EXE"),
            drive
                .join("Program Files")
                .join("Microsoft Office")
                .join("Office16")
                .join("EXCEL.EXE"),
            drive
                .join("Program Files (x86)")
                .join("Microsoft Office")
                .join("Office16")
                .join("EXCEL.EXE"),
            drive
                .join("Program Files")
                .join("Microsoft Office")
                .join("Office15")
                .join("EXCEL.EXE"),
        ];
        for exe in candidates {
            if env.check_file_exists(&exe) {
                return (
                    true,
                    Some(format!("Microsoft Excel verified at {}", exe.display())),
                );
            }
        }
    }

    (
        false,
        Some(
            "Microsoft Excel executable (EXCEL.EXE) not detected. Headless OOXML engine active."
                .into(),
        ),
    )
}

fn detect_primavera_windows(env: &dyn EnvironmentDetector) -> (bool, Option<String>) {
    if let Some(exe_override) = env.env_var("CEMP_PRIMAVERA_EXE") {
        let exe = PathBuf::from(exe_override.trim());
        if env.check_file_exists(&exe) {
            return (
                true,
                Some(format!(
                    "Oracle Primavera P6 (CEMP_PRIMAVERA_EXE) verified at {}",
                    exe.display()
                )),
            );
        }
    }

    for drive in env.windows_drive_roots() {
        let candidates = [
            drive
                .join("Oracle")
                .join("Primavera P6")
                .join("P6 Professional"),
            drive
                .join("Program Files")
                .join("Oracle")
                .join("Primavera P6")
                .join("P6 Professional"),
            drive
                .join("Program Files (x86)")
                .join("Oracle")
                .join("Primavera P6")
                .join("P6 Professional"),
            drive.join("Primavera").join("P6"),
        ];
        for base in candidates {
            let mut search_dirs = vec![base.clone()];
            if env.check_dir_exists(&base) {
                let mut subdirs = env.read_dir_entries(&base);
                subdirs.sort();
                subdirs.reverse();
                search_dirs.extend(subdirs.into_iter().map(|sub| base.join(sub)));
            }
            for dir in search_dirs {
                for bin_name in ["PM.exe", "P6Professional.exe"] {
                    let exe = dir.join(bin_name);
                    if env.check_file_exists(&exe) {
                        return (
                            true,
                            Some(format!("Oracle Primavera P6 verified at {}", exe.display())),
                        );
                    }
                }
            }
        }
    }

    (
        false,
        Some("Oracle Primavera P6 executable (PM.exe) not detected. XER/XML parser active.".into()),
    )
}

fn format_sap2000_verified_detail(
    env: &dyn EnvironmentDetector,
    source_label: &str,
    exe_path: &Path,
) -> String {
    let oapi_dll_present = exe_path
        .parent()
        .is_some_and(|dir| env.check_file_exists(&dir.join("SAP2000v1.dll")));
    let api_note = if oapi_dll_present {
        "SAP2000v1.dll present; live OAPI session was not attached"
    } else {
        "CSI API/OAPI availability was not verified"
    };
    format!(
        "SAP2000{source_label} executable verified at {}; {api_note}",
        exe_path.display()
    )
}

fn detect_sap2000_windows(env: &dyn EnvironmentDetector) -> (bool, Option<String>) {
    if let Some(exe_override) = env.env_var("CEMP_SAP2000_EXE") {
        let exe_path = PathBuf::from(exe_override.trim());
        if env.check_file_exists(&exe_path) {
            return (
                true,
                Some(format_sap2000_verified_detail(
                    env,
                    " (CEMP_SAP2000_EXE)",
                    &exe_path,
                )),
            );
        }
    }

    if let Some(dir_override) = env.env_var("CEMP_SAP2000_INSTALL_DIR") {
        let exe_path = PathBuf::from(dir_override.trim()).join("SAP2000.exe");
        if env.check_file_exists(&exe_path) {
            return (
                true,
                Some(format_sap2000_verified_detail(
                    env,
                    " (CEMP_SAP2000_INSTALL_DIR)",
                    &exe_path,
                )),
            );
        }
    }

    if let Some(reg_exe) = env.windows_registry_sap2000_exe() {
        if env.check_file_exists(&reg_exe) {
            return (
                true,
                Some(format_sap2000_verified_detail(
                    env,
                    " (Registry LocalServer32)",
                    &reg_exe,
                )),
            );
        }
    }

    // Crucial: Computers and Structures folder presence ALONE is NOT proof of SAP2000!
    // Search specifically for the actual SAP2000.exe binary across mounted drives,
    // including flat root installations (e.g. D:\SAP2000.exe) and standard CSI directories.
    for drive in env.windows_drive_roots() {
        for direct_exe in [
            drive.join("SAP2000.exe"),
            drive.join("SAP2000").join("SAP2000.exe"),
        ] {
            if env.check_file_exists(&direct_exe) {
                return (
                    true,
                    Some(format_sap2000_verified_detail(env, "", &direct_exe)),
                );
            }
        }

        let csi_dirs = [
            drive.join("Program Files").join("Computers and Structures"),
            drive
                .join("Program Files (x86)")
                .join("Computers and Structures"),
            drive.join("Computers and Structures"),
            drive.join("CSI"),
        ];

        for csi_dir in csi_dirs {
            if env.check_dir_exists(&csi_dir) {
                let mut entries = env.read_dir_entries(&csi_dir);
                entries.sort();
                entries.reverse();
                for entry in entries {
                    if entry.starts_with("SAP2000") {
                        let exe_path = csi_dir.join(&entry).join("SAP2000.exe");
                        if env.check_file_exists(&exe_path) {
                            return (
                                true,
                                Some(format_sap2000_verified_detail(env, "", &exe_path)),
                            );
                        }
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
    let mut candidate_roots = Vec::new();
    if let Some(root_override) = env
        .env_var("DOTNET_ROOT")
        .or_else(|| env.env_var("CEMP_DOTNET_ROOT"))
    {
        candidate_roots.push(PathBuf::from(root_override.trim()));
    }
    if env.os() == "windows" {
        for drive in env.windows_drive_roots() {
            candidate_roots.push(drive.join("Program Files").join("dotnet"));
        }
    } else {
        candidate_roots.push(PathBuf::from("/usr/share/dotnet"));
        candidate_roots.push(PathBuf::from("/usr/local/share/dotnet"));
    }

    let mut has_runtime = false;
    let mut has_sdk = false;
    for dotnet_root in candidate_roots {
        let runtime_dir = dotnet_root.join("shared").join("Microsoft.NETCore.App");
        if env.check_dir_exists(&runtime_dir) {
            has_runtime = true;
        }
        let sdk_dir = dotnet_root.join("sdk");
        if env.check_dir_exists(&sdk_dir) && !env.read_dir_entries(&sdk_dir).is_empty() {
            has_sdk = true;
        }
    }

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
#[serde(deny_unknown_fields)]
pub struct ExcelInspectParams {
    /// Workspace-relative XLSX path.
    pub input_file: String,
    /// Maximum number of returned non-empty cells per worksheet.
    pub max_cells_per_sheet: Option<usize>,
}

#[derive(Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExcelReadTableParams {
    /// Workspace-relative XLSX path.
    pub input_file: String,
    /// Optional CEMP worksheet name; defaults to the only managed worksheet.
    pub worksheet: Option<String>,
    /// Optional 0-based header row index for external/unmanaged worksheets without `__cemp_metadata`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header_row_index: Option<usize>,
    /// Optional column header used as row identifier for external/unmanaged worksheets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id_column: Option<String>,
    /// Explicit unit overrides keyed by header name for external/unmanaged worksheets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column_units: Option<std::collections::BTreeMap<String, String>>,
    /// Allow mapping an external worksheet without `__cemp_metadata` (automatically enabled when header/id/unit options are set).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_external: Option<bool>,
    /// Fail closed when the workbook contains uncached or error formula cells (`PR-12`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reject_uncached_formulas: Option<bool>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExcelTablePreviewParams {
    /// Workspace-relative XLSX path. A missing file creates a new workbook.
    pub output_file: String,
    /// EngineeringTable worksheet; must match table.definition.worksheet.
    pub worksheet: String,
    pub table: EngineeringTable,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExcelTablePreview {
    pub preview_token: String,
    pub output_file: String,
    pub worksheet: String,
    pub operation: String,
    pub preservation_safe: bool,
    pub preservation_issues: Vec<String>,
    pub columns: Vec<String>,
    pub added_rows: usize,
    pub modified_rows: usize,
    pub unchanged_rows: usize,
    pub deleted_rows: usize,
    pub added_or_modified_rows: usize,
    pub existing_sha256: Option<String>,
    pub project_id: Option<String>,
    pub project_revision: Option<u64>,
    pub rows_to_write: usize,
    pub columns_to_write: usize,
    pub changes_file: bool,
    pub diff_status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff_diagnostic: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExcelApplyReport {
    pub preview_token: String,
    pub output_file: String,
    pub worksheet: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub readback_verified: bool,
    pub manifest_registered: bool,
    pub committed: bool,
    pub warnings: Vec<String>,
    pub recovery_artifacts: Vec<String>,
}

pub fn file_digest(path: &Path) -> Result<(String, u64), String> {
    let bytes =
        fs::read(path).map_err(|error| format!("could not read '{}': {error}", path.display()))?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    Ok((hex::encode(hasher.finalize()), bytes.len() as u64))
}

pub fn load_project_and_manifest(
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

pub(crate) const EXCEL_APPROVAL_TOKEN_DOMAIN: &str = "excel.table.apply.v1";

pub(crate) fn excel_preview_payload_sha256(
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

fn preview_token(
    output_file: &str,
    worksheet: &str,
    table: &EngineeringTable,
    existing_sha256: Option<&str>,
    project_id: Option<&str>,
    project_revision: Option<u64>,
) -> Result<String, String> {
    let payload_sha256 = excel_preview_payload_sha256(
        output_file,
        worksheet,
        table,
        existing_sha256,
        project_id,
        project_revision,
    )?;
    cemp_project::security::SignedApprovalToken::issue(
        EXCEL_APPROVAL_TOKEN_DOMAIN,
        &payload_sha256,
        project_id,
        project_revision,
        cemp_project::security::DEFAULT_APPROVAL_TTL_SECONDS,
    )
}

pub(crate) fn register_excel_artifact_in_manifest(
    workspace: &Path,
    relative_file: &str,
    artifact_type: cemp_project::manifest::ArtifactType,
) -> Result<(bool, Vec<String>), String> {
    let manifest_path = workspace.join("manifest.json");
    if !manifest_path.is_file() {
        return Ok((false, Vec::new()));
    }
    let _lock = cemp_project::acquire_advisory_lock(
        &workspace.join(".cemp").join("manifest.lock"),
        std::time::Duration::from_secs(5),
    )?;
    let mut locked_manifest = ArtifactManifest::load_from_file(&manifest_path)
        .map_err(|e| format!("could not reload manifest under lock: {e}"))?;
    locked_manifest
        .add_artifact_from_file(workspace, relative_file, artifact_type)
        .map_err(|e| e.to_string())?;
    let mut fs = StandardExcelFileSystem;
    match write_manifest_atomically_with_filesystem(workspace, &locked_manifest, &mut fs) {
        ManifestUpdateResult::Committed => Ok((true, Vec::new())),
        ManifestUpdateResult::CommittedWithCleanupWarning { warning, .. } => {
            Ok((true, vec![warning]))
        }
        ManifestUpdateResult::RolledBack { reason } => Err(format!(
            "manifest registration failed (rolled back): {reason}"
        )),
        ManifestUpdateResult::RecoveryRequired {
            reason,
            backup_path,
        } => Err(format!(
            "manifest registration failed ({reason}); recovery artifact at '{}'",
            backup_path.display()
        )),
    }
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
    if params.reject_uncached_formulas.unwrap_or(false) {
        if let Some(ref inv) = report.feature_inventory {
            if inv.formula_cache.uncached_formula_cells > 0
                || inv.formula_cache.error_formula_cells > 0
            {
                return Err(format!(
                    "ERR_EXCEL_FORMULA_CACHE_STALE_OR_ERROR: workbook has {} uncached formula cell(s) and {} error cell(s); run Excel COM recalculation first",
                    inv.formula_cache.uncached_formula_cells,
                    inv.formula_cache.error_formula_cells
                ));
            }
        }
    }
    let use_external = params.allow_external.unwrap_or(false)
        || params.header_row_index.is_some()
        || params.id_column.is_some()
        || params.column_units.is_some();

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
    } else if use_external {
        if report.worksheets.len() == 1 {
            &report.worksheets[0]
        } else {
            candidates
                .clone()
                .next()
                .ok_or_else(|| "multiple worksheets found; specify worksheet".to_string())?
        }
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
    if use_external {
        let ext_opts = cemp_excel::ExternalTableReadOptions {
            header_row_index: params.header_row_index,
            id_column: params.id_column.clone(),
            column_units: params.column_units.clone().unwrap_or_default(),
            ..cemp_excel::ExternalTableReadOptions::default()
        };
        cemp_excel::read_external_table_from_worksheet(sheet, &ext_opts)
            .map_err(|error| error.to_string())
    } else {
        table_from_inspection(sheet).map_err(|error| error.to_string())
    }
}

pub fn handle_excel_table_preview(
    workspace: &Path,
    params: &ExcelTablePreviewParams,
) -> Result<ExcelTablePreview, String> {
    let (output, project, manifest, existing_sha256) = validate_table_request(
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

    let (preservation_safe, preservation_issues) = if output.exists() {
        match assess_workbook_preservation(&output) {
            Ok(report) => (report.is_preservation_safe, report.issues),
            Err(error) => (
                false,
                vec![format!("preservation inspection error: {error}")],
            ),
        }
    } else {
        (true, Vec::new())
    };

    let columns = params
        .table
        .definition
        .columns
        .iter()
        .map(|col| col.name.clone())
        .collect();

    let (diff_status, diff_diagnostic, added_rows, modified_rows, unchanged_rows, deleted_rows) =
        if output.exists() {
            match inspect_workbook(&output) {
                Ok(inspection) => {
                    if let Some(existing_sheet) = inspection
                        .worksheets
                        .iter()
                        .find(|s| s.name == params.worksheet)
                    {
                        match table_from_inspection(existing_sheet) {
                            Ok(existing_table) => {
                                let existing_map: std::collections::BTreeMap<_, _> =
                                    existing_table.rows.iter().map(|r| (&r.id, r)).collect();
                                let new_ids: std::collections::BTreeSet<_> =
                                    params.table.rows.iter().map(|r| &r.id).collect();

                                let mut added = 0;
                                let mut modified = 0;
                                let mut unchanged = 0;
                                for row in &params.table.rows {
                                    if let Some(existing_row) = existing_map.get(&row.id) {
                                        if *existing_row == row {
                                            unchanged += 1;
                                        } else {
                                            modified += 1;
                                        }
                                    } else {
                                        added += 1;
                                    }
                                }
                                let deleted = existing_table
                                    .rows
                                    .iter()
                                    .filter(|r| !new_ids.contains(&r.id))
                                    .count();
                                (
                                    "Calculated".to_string(),
                                    None,
                                    added,
                                    modified,
                                    unchanged,
                                    deleted,
                                )
                            }
                            Err(error) => {
                                let err_str = error.to_string();
                                let (status, diag) = if err_str.contains("missing CEMP metadata")
                                    || err_str.contains("metadata cell is missing")
                                {
                                    (
                                        "WorksheetUnmanaged".to_string(),
                                        format!(
                                            "Target worksheet '{}' is not a CEMP-managed engineering table: {err_str}",
                                            params.worksheet
                                        ),
                                    )
                                } else {
                                    (
                                        "InvalidTableMetadata".to_string(),
                                        format!(
                                            "Target worksheet '{}' contains invalid table metadata: {err_str}",
                                            params.worksheet
                                        ),
                                    )
                                };
                                (status, Some(diag), 0, 0, 0, 0)
                            }
                        }
                    } else {
                        (
                            "NewWorksheet".to_string(),
                            None,
                            params.table.rows.len(),
                            0,
                            0,
                            0,
                        )
                    }
                }
                Err(error) => (
                    "WorkbookUnavailable".to_string(),
                    Some(format!(
                        "Existing workbook inspection failed; row-level diff could not be calculated: {error}"
                    )),
                    0,
                    0,
                    0,
                    0,
                ),
            }
        } else {
            (
                "NewFile".to_string(),
                None,
                params.table.rows.len(),
                0,
                0,
                0,
            )
        };
    let added_or_modified_rows = added_rows + modified_rows;

    Ok(ExcelTablePreview {
        preview_token: token,
        output_file: params.output_file.clone(),
        worksheet: params.worksheet.clone(),
        operation: if existing_sha256.is_some() {
            "Update".into()
        } else {
            "Create".into()
        },
        preservation_safe,
        preservation_issues,
        columns,
        added_rows,
        modified_rows,
        unchanged_rows,
        deleted_rows,
        added_or_modified_rows,
        existing_sha256,
        project_id,
        project_revision,
        rows_to_write: params.table.rows.len(),
        columns_to_write: params.table.definition.columns.len(),
        changes_file: true,
        diff_status,
        diff_diagnostic,
    })
}

fn build_workbook_spec(
    output: &Path,
    worksheet: &str,
    table: &EngineeringTable,
    filesystem: &dyn ExcelFileSystem,
) -> Result<WorkbookSpec, String> {
    if !output.exists() {
        return Ok(WorkbookSpec {
            worksheets: vec![table_to_worksheet_spec(table).map_err(|error| error.to_string())?],
        });
    }
    let inspection = filesystem.inspect_workbook(output)?;
    let replacement = table_to_worksheet_spec(table).map_err(|error| error.to_string())?;
    let mut found = false;
    let mut worksheets = Vec::with_capacity(inspection.worksheets.len() + 1);
    for sheet in &inspection.worksheets {
        if sheet.name == worksheet {
            table_from_inspection(sheet).map_err(|error| {
                format!(
                    "existing worksheet '{}' is not CEMP-managed: {error}",
                    sheet.name
                )
            })?;
            worksheets.push(replacement.clone());
            found = true;
        } else {
            let existing_table = table_from_inspection(sheet).map_err(|error| {
                format!(
                    "existing worksheet '{}' is not CEMP-managed: {error}",
                    sheet.name
                )
            })?;
            let spec =
                table_to_worksheet_spec(&existing_table).map_err(|error| error.to_string())?;
            worksheets.push(spec);
        }
    }
    if !found {
        worksheets.push(replacement);
    }
    Ok(WorkbookSpec { worksheets })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManifestUpdateResult {
    Committed,
    CommittedWithCleanupWarning {
        warning: String,
        backup_path: PathBuf,
    },
    RolledBack {
        reason: String,
    },
    RecoveryRequired {
        reason: String,
        backup_path: PathBuf,
    },
}

fn write_manifest_atomically_with_filesystem(
    workspace: &Path,
    manifest: &ArtifactManifest,
    filesystem: &mut dyn ExcelFileSystem,
) -> ManifestUpdateResult {
    let manifest_path = workspace.join("manifest.json");
    let content = match serde_json::to_string_pretty(manifest) {
        Ok(c) => c,
        Err(error) => {
            return ManifestUpdateResult::RolledBack {
                reason: format!("manifest serialization failed: {error}"),
            }
        }
    };
    let (temporary_path, mut temp_file) = match filesystem.create_temp(workspace, "manifest") {
        Ok(v) => v,
        Err(error) => {
            return ManifestUpdateResult::RolledBack {
                reason: format!("manifest temporary file creation failed: {error}"),
            }
        }
    };
    if let Err(error) = temp_file
        .write_all(content.as_bytes())
        .and_then(|()| temp_file.flush())
    {
        let _ = filesystem.remove_file(&temporary_path);
        return ManifestUpdateResult::RolledBack {
            reason: format!("manifest temporary file write failed: {error}"),
        };
    }
    drop(temp_file);

    let backup_path = match filesystem.backup_file(&manifest_path, "manifest-backup") {
        Ok(p) => p,
        Err(error) => {
            let _ = filesystem.remove_file(&temporary_path);
            return ManifestUpdateResult::RolledBack {
                reason: format!("manifest backup failed: {error}"),
            };
        }
    };

    if let Err(replace_error) = filesystem.rename(&temporary_path, &manifest_path) {
        if let Err(restore_error) = filesystem.rename(&backup_path, &manifest_path) {
            return ManifestUpdateResult::RecoveryRequired {
                reason: format!(
                    "manifest replacement failed: {replace_error}; temporary artifact preserved at '{}'; restoration failed: {restore_error}",
                    temporary_path.display()
                ),
                backup_path,
            };
        }
        let _ = filesystem.remove_file(&temporary_path);
        return ManifestUpdateResult::RolledBack {
            reason: format!(
                "manifest replacement failed; previous manifest restored: {replace_error}"
            ),
        };
    }

    // COMMIT POINT: manifest.json is successfully replaced and committed!
    let _ = filesystem.remove_file(&temporary_path);
    if let Err(cleanup_error) = filesystem.remove_file(&backup_path) {
        ManifestUpdateResult::CommittedWithCleanupWarning {
            warning: format!(
                "manifest replacement committed but backup cleanup failed; recovery artifact preserved at '{}': {cleanup_error}",
                backup_path.display()
            ),
            backup_path,
        }
    } else {
        ManifestUpdateResult::Committed
    }
}

pub fn handle_excel_table_apply(
    workspace: &Path,
    params: &ExcelTableApplyParams,
) -> Result<ExcelApplyReport, String> {
    let mut filesystem = StandardExcelFileSystem;
    handle_excel_table_apply_with_filesystem(workspace, params, &mut filesystem)
}

pub fn handle_excel_table_apply_with_filesystem(
    workspace: &Path,
    params: &ExcelTableApplyParams,
    filesystem: &mut dyn ExcelFileSystem,
) -> Result<ExcelApplyReport, String> {
    handle_excel_table_apply_with_filesystem_and_validator(workspace, params, filesystem, None)
}

pub type ExtraReadbackValidator<'a> = &'a dyn Fn(&EngineeringTable) -> Result<(), String>;
pub type PreReplacementValidator<'a> = &'a dyn Fn() -> Result<(), String>;

pub fn handle_excel_table_apply_with_filesystem_and_validator(
    workspace: &Path,
    params: &ExcelTableApplyParams,
    filesystem: &mut dyn ExcelFileSystem,
    extra_readback_validator: Option<ExtraReadbackValidator<'_>>,
) -> Result<ExcelApplyReport, String> {
    handle_excel_table_apply_with_filesystem_and_validators(
        workspace,
        params,
        filesystem,
        extra_readback_validator,
        None,
    )
}

pub fn handle_excel_table_apply_with_filesystem_and_validators(
    workspace: &Path,
    params: &ExcelTableApplyParams,
    filesystem: &mut dyn ExcelFileSystem,
    extra_readback_validator: Option<ExtraReadbackValidator<'_>>,
    pre_replacement_validator: Option<PreReplacementValidator<'_>>,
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

    let _lock = acquire_workbook_lock(&output)?;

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
    let expected_digest = excel_preview_payload_sha256(
        &params.output_file,
        &params.worksheet,
        &params.table,
        existing_sha256.as_deref(),
        project_id,
        project_revision,
    )?;
    cemp_project::security::SignedApprovalToken::verify_and_consume(
        Some(workspace),
        &params.preview_token,
        EXCEL_APPROVAL_TOKEN_DOMAIN,
        &expected_digest,
        project_id,
        project_revision,
    )?;

    if output.exists() {
        let preservation = filesystem.assess_preservation(&output)?;
        if !preservation.is_preservation_safe {
            return Err(format!(
                "refusing to update Excel workbook '{}' because preservation cannot be guaranteed (fail-closed policy): {}",
                params.output_file,
                preservation.issues.join("; ")
            ));
        }
    }

    let spec = build_workbook_spec(&output, &params.worksheet, &params.table, filesystem)?;
    let directory = output
        .parent()
        .ok_or_else(|| "output path has no parent directory".to_string())?;

    let bytes = filesystem.create_workbook_bytes(&spec)?;
    let (temporary_path, mut temp_file) = filesystem.create_temp(directory, "workbook")?;
    if let Err(error) = temp_file.write_all(&bytes).and_then(|()| temp_file.flush()) {
        let _ = filesystem.remove_file(&temporary_path);
        return Err(format!("failed to write temporary workbook: {error}"));
    }
    drop(temp_file);

    let readback = match filesystem.inspect_workbook(&temporary_path) {
        Ok(inspection) => inspection,
        Err(error) => {
            let _ = filesystem.remove_file(&temporary_path);
            return Err(format!(
                "failed to inspect generated temporary workbook: {error}"
            ));
        }
    };
    let readback_sheet = match readback
        .worksheets
        .iter()
        .find(|sheet| sheet.name == params.worksheet)
    {
        Some(sheet) => sheet,
        None => {
            let _ = filesystem.remove_file(&temporary_path);
            return Err("generated workbook is missing the target worksheet".to_string());
        }
    };
    let imported = match table_from_inspection(readback_sheet) {
        Ok(table) => table,
        Err(error) => {
            let _ = filesystem.remove_file(&temporary_path);
            return Err(format!(
                "failed to map readback sheet to engineering table: {error}"
            ));
        }
    };
    if imported != params.table {
        let _ = filesystem.remove_file(&temporary_path);
        return Err("generated workbook failed semantic table readback verification".into());
    }
    if let Some(validator) = extra_readback_validator {
        if let Err(error) = validator(&imported) {
            let _ = filesystem.remove_file(&temporary_path);
            return Err(format!(
                "generated workbook failed semantic quantity readback verification: {error}"
            ));
        }
    }

    // TOCTOU & containment re-verification immediately before backup
    let rechecked_output =
        cemp_project::manifest::resolve_safe_workspace_path(workspace, &params.output_file)
            .map_err(|error| error.to_string())?;
    if rechecked_output != output {
        let _ = filesystem.remove_file(&temporary_path);
        return Err("target output path resolved inconsistently before replacement; aborting to prevent unsafe write".into());
    }

    let pre_replace_hash = if output.is_file() {
        Some(file_digest(&output)?.0)
    } else {
        None
    };
    if pre_replace_hash != existing_sha256 {
        let _ = filesystem.remove_file(&temporary_path);
        return Err("target workbook was modified or deleted concurrently before replacement; aborting to prevent data loss".into());
    }

    if let Some(validator) = pre_replacement_validator {
        if let Err(error) = validator() {
            let _ = filesystem.remove_file(&temporary_path);
            return Err(format!("pre-replacement validation failed: {error}"));
        }
    }

    let backup_path = if output.exists() {
        let backup = match filesystem.backup_file(&output, "workbook-backup") {
            Ok(p) => p,
            Err(error) => {
                let _ = filesystem.remove_file(&temporary_path);
                return Err(format!(
                    "could not protect existing workbook before replacement: {error}"
                ));
            }
        };

        if let Some(ref expected_hash) = pre_replace_hash {
            let backup_digest_result = filesystem.file_digest(&backup);
            let backup_verification_error = match backup_digest_result {
                Err(error) => Some(format!("backup digest calculation failed: {error}")),
                Ok((backup_hash, _)) if backup_hash != *expected_hash => Some(format!(
                    "backup digest mismatch: expected {expected_hash}, got {backup_hash}"
                )),
                Ok(_) => None,
            };

            if let Some(reason) = backup_verification_error {
                let _ = filesystem.remove_file(&temporary_path);
                if let Err(restore_error) = filesystem.rename(&backup, &output) {
                    return Err(format!(
                        "workbook backup verification failed: {reason}; recovery artifact preserved at '{}'; restoration failed: {restore_error}",
                        backup.display()
                    ));
                }
                return Err(format!(
                    "workbook backup verification failed: {reason}; original workbook restored"
                ));
            }
        }
        Some(backup)
    } else {
        None
    };

    if let Err(replace_error) = filesystem.rename(&temporary_path, &output) {
        if let Some(backup) = &backup_path {
            if let Err(restore_error) = filesystem.rename(backup, &output) {
                return Err(format!(
                    "workbook replacement failed: {replace_error}; recovery artifact preserved at '{}'; temporary artifact preserved at '{}'; restoration failed: {restore_error}",
                    backup.display(),
                    temporary_path.display()
                ));
            }
            let _ = filesystem.remove_file(&temporary_path);
            return Err(format!(
                "workbook replacement failed after verification; previous output restored: {replace_error}"
            ));
        } else {
            let _ = filesystem.remove_file(&temporary_path);
            return Err(format!("atomic workbook creation failed: {replace_error}"));
        }
    }

    let mut registered = false;
    let mut warnings = Vec::new();
    let mut recovery_artifacts = Vec::new();

    if manifest.is_some() {
        let manifest_lock = cemp_project::acquire_advisory_lock(
            &workspace.join(".cemp").join("manifest.lock"),
            std::time::Duration::from_secs(5),
        );
        let manifest_path = workspace.join("manifest.json");
        let add_result = match manifest_lock {
            Ok(_manifest_lock_guard) => {
                let fresh_manifest = ArtifactManifest::load_from_file(&manifest_path)
                    .map_err(|e| format!("could not reload manifest under lock: {e}"));
                match fresh_manifest {
                    Ok(mut locked_manifest) => match locked_manifest.add_artifact_from_file(
                        workspace,
                        &params.output_file,
                        cemp_project::manifest::ArtifactType::ScheduleXlsx,
                    ) {
                        Ok(_) => Ok(write_manifest_atomically_with_filesystem(
                            workspace,
                            &locked_manifest,
                            filesystem,
                        )),
                        Err(error) => Err(error.to_string()),
                    },
                    Err(error) => Err(error),
                }
            }
            Err(error) => Err(error),
        };
        match add_result {
            Ok(ManifestUpdateResult::Committed) => {
                registered = true;
            }
            Ok(ManifestUpdateResult::CommittedWithCleanupWarning {
                warning,
                backup_path: p,
            }) => {
                registered = true;
                warnings.push(warning);
                recovery_artifacts.push(p.display().to_string());
            }
            Ok(ManifestUpdateResult::RolledBack { reason }) => {
                // Manifest safely rolled back to original content.
                // Now restore original workbook!
                let _ = filesystem.remove_file(&output);
                if let Some(backup) = &backup_path {
                    if let Err(restore_error) = filesystem.rename(backup, &output) {
                        return Err(format!(
                            "manifest registration failed: {reason}; recovery artifact preserved at '{}'; workbook restoration failed: {restore_error}",
                            backup.display()
                        ));
                    }
                    return Err(format!(
                        "manifest registration failed: {reason}; previous workbook restored"
                    ));
                } else {
                    return Err(format!(
                        "manifest registration failed: {reason}; created workbook removed"
                    ));
                }
            }
            Ok(ManifestUpdateResult::RecoveryRequired {
                reason,
                backup_path: manifest_backup,
            }) => {
                return Err(format!(
                    "manifest registration failed: {reason}; manifest recovery artifact preserved at '{}'; workbook replacement at '{}'",
                    manifest_backup.display(),
                    output.display()
                ));
            }
            Err(error) => {
                let _ = filesystem.remove_file(&output);
                if let Some(backup) = &backup_path {
                    if let Err(restore_error) = filesystem.rename(backup, &output) {
                        return Err(format!(
                            "manifest registration failed: {error}; recovery artifact preserved at '{}'; restoration failed: {restore_error}",
                            backup.display()
                        ));
                    }
                    return Err(format!(
                        "manifest registration failed: {error}; previous workbook restored"
                    ));
                } else {
                    return Err(format!(
                        "manifest registration failed: {error}; created workbook removed"
                    ));
                }
            }
        }
    }

    if let Some(backup) = backup_path {
        if let Err(cleanup_error) = filesystem.remove_file(&backup) {
            // DO NOT roll back! Transaction is already committed.
            warnings.push(format!(
                "workbook replacement committed but backup cleanup failed; recovery artifact preserved at '{}': {cleanup_error}",
                backup.display()
            ));
            recovery_artifacts.push(backup.display().to_string());
        }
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
        committed: true,
        warnings,
        recovery_artifacts,
    })
}

// -----------------------------------------------------------------------------
// M3.5.3 — DXF-to-Quantity Preview & Apply MCP Tools
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DxfQuantityPreviewParams {
    /// Workspace-relative DXF source file path.
    pub input_file: String,
    /// Workspace-relative target XLSX workbook path.
    pub output_file: String,
    /// Target worksheet name (defaults to 'Quantities').
    #[serde(default)]
    pub worksheet: Option<String>,
    /// Explicit exact case-sensitive layer names to include in takeoff.
    pub selected_layers: Vec<String>,
    /// Explicit deterministic layer takeoff recipes.
    pub recipes: Vec<LayerTakeoffRecipe>,
    /// DXF import policy: 'strict' (default) or 'permissive'.
    #[serde(default)]
    pub import_policy: Option<String>,
    /// Geometry measurement policy: 'strict' (default) or 'permissive'.
    #[serde(default)]
    pub measurement_policy: Option<String>,
    /// Explicit DXF drawing unit override ('mm', 'cm', 'm', 'in', 'ft').
    #[serde(default)]
    pub unit_override: Option<String>,
    /// Optional geometric tolerance overrides (`distance_m`, `angle_rad`).
    #[serde(default)]
    pub tolerance: Option<ToleranceConfig>,
    /// Optional enabled measurement kinds ('length', 'area', 'perimeter', 'circumference').
    #[serde(default)]
    pub enabled_measurements: Option<Vec<String>>,
    /// Optional independent totals for quantity reconciliation.
    #[serde(default)]
    pub expected_totals: Option<Vec<ExpectedQuantityTotalInput>>,
    /// Optional expected active project ID precondition.
    #[serde(default)]
    pub expected_project_id: Option<String>,
    /// Optional expected active project revision precondition.
    #[serde(default)]
    pub expected_project_revision: Option<u64>,
    /// Maximum number of preview quantity rows to return (1..=5000, default 500).
    #[serde(default)]
    pub max_preview_rows: Option<usize>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DxfQuantityApplyParams {
    /// Workspace-relative DXF source file path.
    pub input_file: String,
    /// Workspace-relative target XLSX workbook path.
    pub output_file: String,
    /// Target worksheet name (defaults to 'Quantities').
    #[serde(default)]
    pub worksheet: Option<String>,
    /// Explicit exact case-sensitive layer names to include in takeoff.
    pub selected_layers: Vec<String>,
    /// Explicit deterministic layer takeoff recipes.
    pub recipes: Vec<LayerTakeoffRecipe>,
    /// DXF import policy: 'strict' (default) or 'permissive'.
    #[serde(default)]
    pub import_policy: Option<String>,
    /// Geometry measurement policy: 'strict' (default) or 'permissive'.
    #[serde(default)]
    pub measurement_policy: Option<String>,
    /// Explicit DXF drawing unit override ('mm', 'cm', 'm', 'in', 'ft').
    #[serde(default)]
    pub unit_override: Option<String>,
    /// Optional geometric tolerance overrides (`distance_m`, `angle_rad`).
    #[serde(default)]
    pub tolerance: Option<ToleranceConfig>,
    /// Optional enabled measurement kinds ('length', 'area', 'perimeter', 'circumference').
    #[serde(default)]
    pub enabled_measurements: Option<Vec<String>>,
    /// Optional independent totals for quantity reconciliation.
    #[serde(default)]
    pub expected_totals: Option<Vec<ExpectedQuantityTotalInput>>,
    /// Optional expected active project ID precondition.
    #[serde(default)]
    pub expected_project_id: Option<String>,
    /// Optional expected active project revision precondition.
    #[serde(default)]
    pub expected_project_revision: Option<u64>,
    /// Deterministic preview token (`sha256:<hex>`) returned by `cemp_dxf_quantity_preview`.
    pub preview_token: String,
    /// Must be `true`. Apply is never implicit.
    pub approved: bool,
    /// Must be `true` when applying a partial takeoff with import warnings or geometry diagnostics.
    #[serde(default)]
    pub allow_partial_results: Option<bool>,
}

fn parse_dxf_quantity_import_policy(raw: Option<&str>) -> Result<ImportPolicy, String> {
    match raw.unwrap_or("strict") {
        s if s.eq_ignore_ascii_case("strict") => Ok(ImportPolicy::Strict),
        s if s.eq_ignore_ascii_case("permissive") => Ok(ImportPolicy::Permissive),
        other => Err(format!(
            "unsupported import_policy '{other}': expected 'strict' or 'permissive'"
        )),
    }
}

fn parse_dxf_quantity_measurement_policy(raw: Option<&str>) -> Result<MeasurementPolicy, String> {
    match raw.unwrap_or("strict") {
        s if s.eq_ignore_ascii_case("strict") => Ok(MeasurementPolicy::Strict),
        s if s.eq_ignore_ascii_case("permissive") => Ok(MeasurementPolicy::Permissive),
        other => Err(format!(
            "unsupported measurement_policy '{other}': expected 'strict' or 'permissive'"
        )),
    }
}

fn parse_dxf_quantity_unit_override(raw: Option<&str>) -> Result<Option<DxfDrawingUnits>, String> {
    let parsed = parse_dxf_units(raw)?;
    if matches!(parsed, Some(DxfDrawingUnits::Unitless)) {
        return Err("unit_override cannot be 'unitless'; specify a concrete physical unit ('mm', 'cm', 'm', 'in', 'ft')".into());
    }
    Ok(parsed)
}

fn parse_enabled_measurements(
    raw: Option<&[String]>,
) -> Result<Option<Vec<GeometryMeasurementKind>>, String> {
    let Some(items) = raw else {
        return Ok(None);
    };
    let mut kinds = Vec::with_capacity(items.len());
    for item in items {
        let kind = match item.as_str() {
            s if s.eq_ignore_ascii_case("length") => GeometryMeasurementKind::Length,
            s if s.eq_ignore_ascii_case("area") => GeometryMeasurementKind::Area,
            s if s.eq_ignore_ascii_case("perimeter") => GeometryMeasurementKind::Perimeter,
            s if s.eq_ignore_ascii_case("circumference") => GeometryMeasurementKind::Circumference,
            other => {
                return Err(format!(
                    "unsupported measurement kind '{other}' in enabled_measurements: expected 'length', 'area', 'perimeter', or 'circumference'"
                ))
            }
        };
        kinds.push(kind);
    }
    Ok(Some(kinds))
}

#[allow(clippy::too_many_arguments)]
fn build_dxf_quantity_request(
    input_file: &str,
    output_file: &str,
    worksheet: Option<&str>,
    selected_layers: &[String],
    recipes: &[LayerTakeoffRecipe],
    import_policy: Option<&str>,
    measurement_policy: Option<&str>,
    unit_override: Option<&str>,
    tolerance: Option<ToleranceConfig>,
    enabled_measurements: Option<&[String]>,
    expected_totals: Option<&[ExpectedQuantityTotalInput]>,
    expected_project_id: Option<&str>,
    expected_project_revision: Option<u64>,
) -> Result<DxfQuantityRequest, String> {
    let import_policy = parse_dxf_quantity_import_policy(import_policy)?;
    let measurement_policy = parse_dxf_quantity_measurement_policy(measurement_policy)?;
    let unit_override = parse_dxf_quantity_unit_override(unit_override)?;
    let enabled_measurements = parse_enabled_measurements(enabled_measurements)?;
    let worksheet = worksheet.unwrap_or("Quantities").to_string();

    Ok(DxfQuantityRequest {
        input_file: input_file.to_string(),
        output_file: output_file.to_string(),
        worksheet,
        import_policy,
        unit_override,
        measurement_policy,
        enabled_measurements,
        tolerance,
        selected_layers: selected_layers.to_vec(),
        recipes: recipes.to_vec(),
        expected_totals: expected_totals.map(|s| s.to_vec()),
        expected_project_id: expected_project_id.map(ToOwned::to_owned),
        expected_project_revision,
    })
}

pub fn handle_dxf_quantity_preview(
    workspace: &Path,
    params: &DxfQuantityPreviewParams,
) -> Result<DxfQuantityPreview, String> {
    let max_rows = params.max_preview_rows.unwrap_or(500);
    if max_rows == 0 || max_rows > 5000 {
        return Err("max_preview_rows must be between 1 and 5000".into());
    }

    let request = build_dxf_quantity_request(
        &params.input_file,
        &params.output_file,
        params.worksheet.as_deref(),
        &params.selected_layers,
        &params.recipes,
        params.import_policy.as_deref(),
        params.measurement_policy.as_deref(),
        params.unit_override.as_deref(),
        params.tolerance,
        params.enabled_measurements.as_deref(),
        params.expected_totals.as_deref(),
        params.expected_project_id.as_deref(),
        params.expected_project_revision,
    )?;

    let mut preview = preview_dxf_quantity(workspace, &request)?;
    if preview.quantity_rows.len() > max_rows {
        preview.quantity_rows.truncate(max_rows);
        preview.quantity_report.rows.truncate(max_rows);
        preview.table.rows.truncate(max_rows);
        preview.preview_rows_truncated = true;
    }
    Ok(preview)
}

pub fn handle_dxf_quantity_apply(
    workspace: &Path,
    params: &DxfQuantityApplyParams,
) -> Result<DxfQuantityApplyReport, String> {
    let mut filesystem = StandardExcelFileSystem;
    handle_dxf_quantity_apply_with_filesystem(workspace, params, &mut filesystem)
}

pub fn handle_dxf_quantity_apply_with_filesystem(
    workspace: &Path,
    params: &DxfQuantityApplyParams,
    filesystem: &mut dyn ExcelFileSystem,
) -> Result<DxfQuantityApplyReport, String> {
    if !params.approved {
        return Err(
            "DXF quantity apply requires explicit approved=true after reviewing the preview".into(),
        );
    }

    let request = build_dxf_quantity_request(
        &params.input_file,
        &params.output_file,
        params.worksheet.as_deref(),
        &params.selected_layers,
        &params.recipes,
        params.import_policy.as_deref(),
        params.measurement_policy.as_deref(),
        params.unit_override.as_deref(),
        params.tolerance,
        params.enabled_measurements.as_deref(),
        params.expected_totals.as_deref(),
        params.expected_project_id.as_deref(),
        params.expected_project_revision,
    )?;

    let apply_request = DxfQuantityApplyRequest {
        request,
        preview_token: params.preview_token.clone(),
        approved: params.approved,
        allow_partial_results: params.allow_partial_results.unwrap_or(false),
    };

    apply_dxf_quantity_with_filesystem(workspace, &apply_request, filesystem)
}

pub use crate::workflows::autocad::{
    apply_drawing_change_workflow, apply_drawing_change_workflow_with_slot,
    export_dxf_copy_workflow, export_dxf_copy_workflow_with_slot, get_autocad_status_workflow,
    get_autocad_status_workflow_with_slot, inspect_drawing_workflow,
    inspect_drawing_workflow_with_slot, preview_drawing_change_workflow,
    preview_drawing_change_workflow_with_slot, AutocadDrawingApplyParams,
    AutocadDrawingInspectParams, AutocadDrawingPreviewParams, AutocadExportDxfCopyParams,
    AutocadExportDxfReport, AutocadInspectionReport, AutocadStatusParams, AutocadStatusReport,
    DrawingApplyResponse, DrawingPreviewResponse,
};

pub async fn handle_autocad_status(
    workspace: &Path,
    params: &AutocadStatusParams,
) -> Result<AutocadStatusReport, String> {
    get_autocad_status_workflow(workspace, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_autocad_status_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &AutocadStatusParams,
) -> Result<AutocadStatusReport, String> {
    get_autocad_status_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_autocad_drawing_inspect(
    workspace: &Path,
    params: &AutocadDrawingInspectParams,
) -> Result<AutocadInspectionReport, String> {
    inspect_drawing_workflow(workspace, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_autocad_drawing_inspect_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &AutocadDrawingInspectParams,
) -> Result<AutocadInspectionReport, String> {
    inspect_drawing_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_autocad_drawing_preview_change(
    workspace: &Path,
    params: &AutocadDrawingPreviewParams,
) -> Result<DrawingPreviewResponse, String> {
    preview_drawing_change_workflow(workspace, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_autocad_drawing_preview_change_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &AutocadDrawingPreviewParams,
) -> Result<DrawingPreviewResponse, String> {
    preview_drawing_change_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_autocad_drawing_apply_change(
    workspace: &Path,
    params: &AutocadDrawingApplyParams,
) -> Result<DrawingApplyResponse, String> {
    apply_drawing_change_workflow(workspace, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_autocad_drawing_apply_change_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &AutocadDrawingApplyParams,
) -> Result<DrawingApplyResponse, String> {
    apply_drawing_change_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_autocad_drawing_export_dxf_copy(
    workspace: &Path,
    params: &AutocadExportDxfCopyParams,
) -> Result<AutocadExportDxfReport, String> {
    export_dxf_copy_workflow(workspace, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_autocad_drawing_export_dxf_copy_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &AutocadExportDxfCopyParams,
) -> Result<AutocadExportDxfReport, String> {
    export_dxf_copy_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub use crate::tools_cad_h3::*;
pub use crate::workflows::rfem::{
    apply_rfem_export_workflow, apply_rfem_export_workflow_with_slot, apply_rfem_model_workflow,
    apply_rfem_model_workflow_with_slot, build_analysis_confirmation_phrase,
    build_confirmation_phrase, build_harness_analysis_preview_details,
    build_harness_preview_details, build_harness_results_preview_details,
    build_results_confirmation_phrase, classify_analysis_outcome, classify_apply_outcome,
    extract_rfem_dynamic_results_workflow, extract_rfem_dynamic_results_workflow_with_slot,
    extract_rfem_results_workflow, extract_rfem_results_workflow_with_slot,
    get_rfem_application_info_workflow, get_rfem_application_info_workflow_with_slot,
    get_rfem_health_workflow, get_rfem_health_workflow_with_slot, inspect_rfem_model_workflow,
    inspect_rfem_model_workflow_with_slot, observe_rfem_results_preview_workflow,
    observe_rfem_results_preview_workflow_with_slot, preview_rfem_analysis_workflow,
    preview_rfem_export_workflow, preview_rfem_model_workflow, preview_rfem_results_workflow,
    reconcile_rfem_analysis_workflow, reconcile_rfem_analysis_workflow_with_slot,
    run_rfem_analysis_workflow, run_rfem_analysis_workflow_with_slot, validate_harness_plan_hash,
    verify_analysis_confirmation_phrase, verify_confirmation_phrase,
    verify_persisted_result_bundle_on_disk, verify_results_confirmation_phrase,
    PersistedResultBundleVerification, RfemAnalysisPreviewParams, RfemAnalysisPreviewReport,
    RfemAnalysisReconcileParams, RfemAnalysisReconciliationReport, RfemAnalysisRunParams,
    RfemAnalysisRunReport, RfemApplicationInfoParams, RfemApplicationInfoReport,
    RfemDynamicResultsExtractParams, RfemDynamicResultsExtractReport, RfemExportApplyParams,
    RfemExportApplyReport, RfemExportApprovalToken, RfemExportPreviewParams,
    RfemExportPreviewReport, RfemHealthParams, RfemHealthReport, RfemInspectModelParams,
    RfemInspectModelReport, RfemModelApplyParams, RfemModelApplyReport, RfemModelApprovalToken,
    RfemModelPreviewParams, RfemModelPreviewReport, RfemResultsApprovalToken,
    RfemResultsExtractParams, RfemResultsExtractReport, RfemResultsPreviewParams,
    RfemResultsPreviewReport, RfemVerificationReport,
};
pub use crate::workflows::verification::{
    run_rfem_analysis_provenance_workflow, run_structural_verification_workflow,
    LoadingFactorEntryDto, ManifestVerificationSummary, RfemAnalysisProvenanceAction,
    RfemAnalysisProvenanceParams, RfemAnalysisProvenanceReport, StructuralVerifyParams,
    StructuralVerifyToolReport,
};

pub async fn handle_rfem_health(
    workspace: &Path,
    params: &RfemHealthParams,
) -> Result<RfemHealthReport, String> {
    get_rfem_health_workflow(workspace, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_rfem_health_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &RfemHealthParams,
) -> Result<RfemHealthReport, String> {
    get_rfem_health_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_rfem_application_info(
    workspace: &Path,
    params: &RfemApplicationInfoParams,
) -> Result<RfemApplicationInfoReport, String> {
    get_rfem_application_info_workflow(workspace, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_rfem_application_info_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &RfemApplicationInfoParams,
) -> Result<RfemApplicationInfoReport, String> {
    get_rfem_application_info_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_rfem_model_inspect(
    workspace: &Path,
    params: &RfemInspectModelParams,
) -> Result<RfemInspectModelReport, String> {
    inspect_rfem_model_workflow(workspace, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_rfem_model_inspect_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &RfemInspectModelParams,
) -> Result<RfemInspectModelReport, String> {
    inspect_rfem_model_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_rfem_model_preview(
    workspace: &Path,
    params: &RfemModelPreviewParams,
) -> Result<RfemModelPreviewReport, String> {
    preview_rfem_model_workflow(workspace, params).map_err(|e| e.to_string())
}

pub async fn handle_rfem_model_apply(
    workspace: &Path,
    params: &RfemModelApplyParams,
) -> Result<RfemModelApplyReport, String> {
    apply_rfem_model_workflow(workspace, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_rfem_model_apply_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &RfemModelApplyParams,
) -> Result<RfemModelApplyReport, String> {
    apply_rfem_model_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub fn handle_rfem_analysis_preview(
    workspace: &Path,
    params: &RfemAnalysisPreviewParams,
) -> Result<RfemAnalysisPreviewReport, String> {
    preview_rfem_analysis_workflow(workspace, params).map_err(|e| e.to_string())
}

pub async fn handle_rfem_analysis_run(
    workspace: &Path,
    params: &RfemAnalysisRunParams,
) -> Result<RfemAnalysisRunReport, String> {
    run_rfem_analysis_workflow(workspace, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_rfem_analysis_run_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &RfemAnalysisRunParams,
) -> Result<RfemAnalysisRunReport, String> {
    run_rfem_analysis_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_rfem_analysis_reconcile(
    workspace: &Path,
    params: &RfemAnalysisReconcileParams,
) -> Result<RfemAnalysisReconciliationReport, String> {
    reconcile_rfem_analysis_workflow(workspace, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_rfem_analysis_reconcile_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &RfemAnalysisReconcileParams,
) -> Result<RfemAnalysisReconciliationReport, String> {
    reconcile_rfem_analysis_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_rfem_results_preview(
    workspace: &Path,
    params: &RfemResultsPreviewParams,
) -> Result<RfemResultsPreviewReport, String> {
    preview_rfem_results_workflow(workspace, params).map_err(|e| e.to_string())
}

pub async fn handle_rfem_results_extract(
    workspace: &Path,
    params: &RfemResultsExtractParams,
) -> Result<RfemResultsExtractReport, String> {
    extract_rfem_results_workflow(workspace, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_rfem_results_extract_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &RfemResultsExtractParams,
) -> Result<RfemResultsExtractReport, String> {
    extract_rfem_results_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_rfem_dynamic_results_extract(
    workspace: &Path,
    params: &RfemDynamicResultsExtractParams,
) -> Result<RfemDynamicResultsExtractReport, String> {
    extract_rfem_dynamic_results_workflow(workspace, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_rfem_dynamic_results_extract_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &RfemDynamicResultsExtractParams,
) -> Result<RfemDynamicResultsExtractReport, String> {
    extract_rfem_dynamic_results_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_rfem_export_preview(
    workspace: &Path,
    params: &RfemExportPreviewParams,
) -> Result<RfemExportPreviewReport, String> {
    preview_rfem_export_workflow(workspace, params).map_err(|e| e.to_string())
}

pub async fn handle_rfem_export_apply(
    workspace: &Path,
    params: &RfemExportApplyParams,
) -> Result<RfemExportApplyReport, String> {
    apply_rfem_export_workflow(workspace, params)
        .await
        .map_err(|e| e.to_string())
}

pub async fn handle_rfem_export_apply_with_slot(
    workspace: &Path,
    slot: &crate::workers::runtime::PersistentWorkerSlot,
    params: &RfemExportApplyParams,
) -> Result<RfemExportApplyReport, String> {
    apply_rfem_export_workflow_with_slot(workspace, slot, params)
        .await
        .map_err(|e| e.to_string())
}

pub fn handle_structural_verify(
    workspace: &Path,
    params: &StructuralVerifyParams,
) -> Result<StructuralVerifyToolReport, String> {
    run_structural_verification_workflow(workspace, params)
}

pub fn handle_rfem_analysis_provenance(
    workspace: &Path,
    params: &RfemAnalysisProvenanceParams,
) -> Result<RfemAnalysisProvenanceReport, String> {
    run_rfem_analysis_provenance_workflow(workspace, params)
}

#[cfg(test)]
mod excel_tests {
    use super::*;
    use cemp_excel::WorksheetSpec;
    use cemp_units::{
        TableCell, TableCellValue, TableColumn, TableDataType, TableDefinition, TableRow,
    };

    fn ensure_excel_test_signing_key() {
        static INIT: std::sync::Once = std::sync::Once::new();
        INIT.call_once(|| {
            if cemp_project::security::get_approval_signing_key().is_err() {
                #[cfg(debug_assertions)]
                cemp_project::security::set_test_approval_signing_key(Some(vec![0x42u8; 32]))
                    .expect("configure excel test signing key");
                #[cfg(not(debug_assertions))]
                std::env::set_var(
                    cemp_project::security::ENV_PLATFORM_APPROVAL_KEY,
                    "cemp_test_approval_secret_key_32_bytes_long!",
                );
            }
        });
    }

    fn table() -> EngineeringTable {
        ensure_excel_test_signing_key();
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

    fn table_beams() -> EngineeringTable {
        EngineeringTable {
            definition: TableDefinition {
                id: "beams".into(),
                name: "Beams".into(),
                worksheet: "Beams".into(),
                columns: vec![TableColumn {
                    id: "length".into(),
                    name: "Length".into(),
                    data_type: TableDataType::Integer,
                    required: true,
                }],
                provenance: None,
            },
            rows: vec![TableRow {
                id: "B-1".into(),
                cells: vec![TableCell {
                    value: TableCellValue::Integer(6000),
                    source: None,
                }],
            }],
        }
    }

    fn table_columns() -> EngineeringTable {
        EngineeringTable {
            definition: TableDefinition {
                id: "columns".into(),
                name: "Columns".into(),
                worksheet: "Columns".into(),
                columns: vec![TableColumn {
                    id: "height".into(),
                    name: "Height".into(),
                    data_type: TableDataType::Integer,
                    required: true,
                }],
                provenance: None,
            },
            rows: vec![TableRow {
                id: "C-1".into(),
                cells: vec![TableCell {
                    value: TableCellValue::Integer(3500),
                    source: None,
                }],
            }],
        }
    }

    #[derive(Default)]
    struct InjectedExcelFileSystem {
        base: StandardExcelFileSystem,
        fail_create_temp_label: Option<String>,
        fail_replace_rename: bool,
        fail_restore_rename: bool,
        fail_manifest_replace: bool,
        fail_manifest_restore: bool,
        fail_manifest_cleanup: bool,
        fail_workbook_backup_cleanup: bool,
        fail_backup: bool,
        fail_readback: bool,
        fail_backup_digest: bool,
        corrupt_backup_digest: bool,
    }

    impl ExcelFileSystem for InjectedExcelFileSystem {
        fn file_digest(&self, path: &Path) -> Result<(String, u64), String> {
            let path_str = path.to_string_lossy();
            if self.fail_backup_digest && path_str.contains("backup") {
                return Err("injected backup digest failure".into());
            }
            if self.corrupt_backup_digest && path_str.contains("backup") {
                return Ok(("0".repeat(64), 1234));
            }
            self.base.file_digest(path)
        }
        fn backup_file(&mut self, source: &Path, prefix: &str) -> Result<PathBuf, String> {
            if self.fail_backup {
                return Err("injected backup creation failure".into());
            }
            self.base.backup_file(source, prefix)
        }

        fn create_temp(
            &mut self,
            directory: &Path,
            prefix: &str,
        ) -> Result<(PathBuf, Box<dyn Write>), String> {
            if let Some(ref label) = self.fail_create_temp_label {
                if prefix.contains(label) {
                    return Err(format!("injected temp creation failure for {prefix}"));
                }
            }
            self.base.create_temp(directory, prefix)
        }

        fn rename(&mut self, from: &Path, to: &Path) -> Result<(), String> {
            let from_str = from.to_string_lossy();
            let to_str = to.to_string_lossy();

            if self.fail_restore_rename && from_str.contains("backup") && to_str.ends_with(".xlsx")
            {
                return Err("injected restore failure".into());
            }

            if self.fail_manifest_replace
                && from_str.contains(".manifest.cemp-tmp-")
                && to_str.ends_with("manifest.json")
            {
                return Err("injected manifest replacement failure".into());
            }

            if self.fail_manifest_restore
                && from_str.contains("manifest-backup")
                && to_str.ends_with("manifest.json")
            {
                return Err("injected manifest restoration failure".into());
            }

            if self.fail_replace_rename
                && from_str.contains(".workbook.cemp-tmp-")
                && to_str.ends_with(".xlsx")
            {
                return Err("injected replacement failure".into());
            }

            self.base.rename(from, to)
        }

        fn remove_file(&mut self, path: &Path) -> Result<(), String> {
            let path_str = path.to_string_lossy();
            if self.fail_manifest_cleanup && path_str.contains("manifest-backup") {
                return Err("injected manifest backup cleanup failure".into());
            }
            if self.fail_workbook_backup_cleanup && path_str.contains("workbook-backup") {
                return Err("injected workbook backup cleanup failure".into());
            }
            self.base.remove_file(path)
        }

        fn inspect_workbook(&self, path: &Path) -> Result<cemp_excel::WorkbookInspection, String> {
            if self.fail_readback {
                return Err("injected readback inspection failure".into());
            }
            self.base.inspect_workbook(path)
        }

        fn assess_preservation(
            &self,
            path: &Path,
        ) -> Result<cemp_excel::WorkbookPreservationReport, String> {
            self.base.assess_preservation(path)
        }

        fn create_workbook_bytes(&self, spec: &WorkbookSpec) -> Result<Vec<u8>, String> {
            self.base.create_workbook_bytes(spec)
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
        assert_eq!(preview.operation, "Create");
        assert!(preview.preservation_safe);
        assert!(preview.preservation_issues.is_empty());
        assert_eq!(preview.columns, vec!["Count".to_string()]);
        assert_eq!(preview.added_or_modified_rows, 1);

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
                ..Default::default()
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

    #[test]
    fn multi_sheet_cemp_managed_workbook_update_succeeds() {
        let directory = tempfile::tempdir().unwrap();
        let file_path = directory.path().join("structure.xlsx");

        // Create initial workbook with two CEMP sheets: Beams and Columns
        let spec = WorkbookSpec {
            worksheets: vec![
                table_to_worksheet_spec(&table_beams()).unwrap(),
                table_to_worksheet_spec(&table_columns()).unwrap(),
            ],
        };
        let bytes = cemp_excel::workbook_to_buffer(&spec).unwrap();
        fs::write(&file_path, bytes).unwrap();

        // Update Beams sheet with a second row
        let mut updated_beams = table_beams();
        updated_beams.rows.push(TableRow {
            id: "B-2".into(),
            cells: vec![TableCell {
                value: TableCellValue::Integer(8000),
                source: None,
            }],
        });

        let params = ExcelTablePreviewParams {
            output_file: "structure.xlsx".into(),
            worksheet: "Beams".into(),
            table: updated_beams.clone(),
        };

        let preview = handle_excel_table_preview(directory.path(), &params).unwrap();
        assert_eq!(preview.operation, "Update");
        assert!(preview.preservation_safe);
        assert!(preview.preservation_issues.is_empty());

        let report = handle_excel_table_apply(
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

        assert!(report.readback_verified);

        // Verify that both sheets exist and are valid CEMP tables
        let read_beams = handle_excel_read_table(
            directory.path(),
            &ExcelReadTableParams {
                input_file: "structure.xlsx".into(),
                worksheet: Some("Beams".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(read_beams, updated_beams);

        let read_columns = handle_excel_read_table(
            directory.path(),
            &ExcelReadTableParams {
                input_file: "structure.xlsx".into(),
                worksheet: Some("Columns".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(read_columns, table_columns());
    }

    #[test]
    fn fail_closed_rejects_unmanaged_sheet_and_preserves_target_sha() {
        let directory = tempfile::tempdir().unwrap();
        let file_path = directory.path().join("mixed.xlsx");

        // Create workbook with one CEMP sheet and one raw unmanaged sheet
        let spec = WorkbookSpec {
            worksheets: vec![
                table_to_worksheet_spec(&table()).unwrap(),
                WorksheetSpec {
                    name: "ManualNotes".into(),
                    rows: vec![vec![CellValue::Text(
                        "Non-CEMP unmanaged user notes".into(),
                    )]],
                },
            ],
        };
        cemp_excel::create_workbook(&file_path, &spec).unwrap();

        let initial_digest = file_digest(&file_path).unwrap().0;

        let params = ExcelTablePreviewParams {
            output_file: "mixed.xlsx".into(),
            worksheet: "Schedule".into(),
            table: table(),
        };

        let preview = handle_excel_table_preview(directory.path(), &params).unwrap();
        assert!(!preview.preservation_safe);
        assert!(preview
            .preservation_issues
            .iter()
            .any(|i| i.contains("ManualNotes")));

        let apply_result = handle_excel_table_apply(
            directory.path(),
            &ExcelTableApplyParams {
                output_file: params.output_file,
                worksheet: params.worksheet,
                table: params.table,
                preview_token: preview.preview_token,
                approved: true,
                expected_project_revision: None,
            },
        );

        let error = apply_result.unwrap_err();
        assert!(error.contains("fail-closed policy"));
        assert!(error.contains("ManualNotes"));

        // Crucial: Target workbook SHA-256 MUST be untouched
        let post_digest = file_digest(&file_path).unwrap().0;
        assert_eq!(
            initial_digest, post_digest,
            "target file was modified despite fail-closed rejection!"
        );
    }

    #[test]
    fn fail_closed_rejects_formulas_and_preserves_sha() {
        let directory = tempfile::tempdir().unwrap();
        let file_path = directory.path().join("formulas.xlsx");

        let spec = WorkbookSpec {
            worksheets: vec![WorksheetSpec {
                name: "Schedule".into(),
                rows: vec![
                    vec![
                        CellValue::Text("__cemp_metadata".into()),
                        CellValue::Text("{}".into()),
                    ],
                    vec![
                        CellValue::Text("__cemp_row_id".into()),
                        CellValue::Text("val|Val|__cemp_number".into()),
                    ],
                    vec![
                        CellValue::Text("R-1".into()),
                        CellValue::Error("SUM(A1:A2)".into()),
                    ],
                ],
            }],
        };
        cemp_excel::create_workbook(&file_path, &spec).unwrap();

        let initial_digest = file_digest(&file_path).unwrap().0;

        let params = ExcelTablePreviewParams {
            output_file: "formulas.xlsx".into(),
            worksheet: "Schedule".into(),
            table: table(),
        };

        let preview = handle_excel_table_preview(directory.path(), &params).unwrap();
        assert!(!preview.preservation_safe);
        assert!(preview
            .preservation_issues
            .iter()
            .any(|i| i.contains("formula cells")));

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

        assert!(error.contains("fail-closed policy"));
        let post_digest = file_digest(&file_path).unwrap().0;
        assert_eq!(initial_digest, post_digest);
    }

    #[test]
    fn target_workbook_concurrency_locking() {
        let directory = tempfile::tempdir().unwrap();
        let target_path = directory.path().join("concurrent.xlsx");

        let params = ExcelTablePreviewParams {
            output_file: "concurrent.xlsx".into(),
            worksheet: "Schedule".into(),
            table: table(),
        };
        let preview = handle_excel_table_preview(directory.path(), &params).unwrap();

        // Acquire lock manually
        let lock_guard = acquire_workbook_lock(&target_path).unwrap();

        // While locked, another apply must be rejected
        let error = handle_excel_table_apply(
            directory.path(),
            &ExcelTableApplyParams {
                output_file: params.output_file.clone(),
                worksheet: params.worksheet.clone(),
                table: params.table.clone(),
                preview_token: preview.preview_token.clone(),
                approved: true,
                expected_project_revision: None,
            },
        )
        .unwrap_err();

        assert!(error.contains("locked by another in-progress operation"));

        // Drop the lock
        drop(lock_guard);

        // Now apply succeeds
        let report = handle_excel_table_apply(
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

        assert!(report.readback_verified);
    }

    #[test]
    fn failure_injection_temp_creation_error_leaves_target_untouched() {
        let directory = tempfile::tempdir().unwrap();
        let params = ExcelTablePreviewParams {
            output_file: "fail_temp.xlsx".into(),
            worksheet: "Schedule".into(),
            table: table(),
        };
        let preview = handle_excel_table_preview(directory.path(), &params).unwrap();

        let mut filesystem = InjectedExcelFileSystem {
            fail_create_temp_label: Some("workbook".into()),
            ..Default::default()
        };

        let error = handle_excel_table_apply_with_filesystem(
            directory.path(),
            &ExcelTableApplyParams {
                output_file: params.output_file.clone(),
                worksheet: params.worksheet.clone(),
                table: params.table.clone(),
                preview_token: preview.preview_token,
                approved: true,
                expected_project_revision: None,
            },
            &mut filesystem,
        )
        .unwrap_err();

        assert!(error.contains("injected temp creation failure"));
        assert!(!directory.path().join("fail_temp.xlsx").exists());
    }

    #[test]
    fn failure_injection_readback_error_cleans_temp_and_preserves_target() {
        let directory = tempfile::tempdir().unwrap();
        let params = ExcelTablePreviewParams {
            output_file: "fail_readback.xlsx".into(),
            worksheet: "Schedule".into(),
            table: table(),
        };
        let preview = handle_excel_table_preview(directory.path(), &params).unwrap();

        let mut filesystem = InjectedExcelFileSystem {
            fail_readback: true,
            ..Default::default()
        };

        let error = handle_excel_table_apply_with_filesystem(
            directory.path(),
            &ExcelTableApplyParams {
                output_file: params.output_file.clone(),
                worksheet: params.worksheet.clone(),
                table: params.table.clone(),
                preview_token: preview.preview_token,
                approved: true,
                expected_project_revision: None,
            },
            &mut filesystem,
        )
        .unwrap_err();

        assert!(error.contains("failed to inspect generated temporary workbook"));
        assert!(!directory.path().join("fail_readback.xlsx").exists());
        // Verify no orphaned temporary workbook artifacts remain (`.cemp` holds the security ledger)
        let entries: Vec<_> = fs::read_dir(directory.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .filter(|name| name != ".cemp")
            .collect();
        assert!(entries.is_empty(), "leaked temp files: {entries:?}");
    }

    #[test]
    fn failure_injection_replacement_failure_restores_original_target() {
        let directory = tempfile::tempdir().unwrap();
        let target_file = "schedule_replace_fail.xlsx";
        let target_path = directory.path().join(target_file);

        // Create initial valid workbook
        let initial_spec = WorkbookSpec {
            worksheets: vec![table_to_worksheet_spec(&table()).unwrap()],
        };
        fs::write(
            &target_path,
            cemp_excel::workbook_to_buffer(&initial_spec).unwrap(),
        )
        .unwrap();
        let initial_digest = file_digest(&target_path).unwrap().0;

        let mut updated = table();
        updated.rows.push(TableRow {
            id: "R-2".into(),
            cells: vec![TableCell {
                value: TableCellValue::Integer(99),
                source: None,
            }],
        });

        let params = ExcelTablePreviewParams {
            output_file: target_file.into(),
            worksheet: "Schedule".into(),
            table: updated.clone(),
        };
        let preview = handle_excel_table_preview(directory.path(), &params).unwrap();

        let mut filesystem = InjectedExcelFileSystem {
            fail_replace_rename: true,
            ..Default::default()
        };

        let error = handle_excel_table_apply_with_filesystem(
            directory.path(),
            &ExcelTableApplyParams {
                output_file: params.output_file.clone(),
                worksheet: params.worksheet.clone(),
                table: params.table.clone(),
                preview_token: preview.preview_token,
                approved: true,
                expected_project_revision: None,
            },
            &mut filesystem,
        )
        .unwrap_err();

        assert!(error.contains("previous output restored"));
        let post_digest = file_digest(&target_path).unwrap().0;
        assert_eq!(
            initial_digest, post_digest,
            "original workbook was not restored!"
        );
    }

    #[test]
    fn failure_injection_replacement_and_restore_failure_reports_recovery_artifact() {
        let directory = tempfile::tempdir().unwrap();
        let target_file = "schedule_disaster.xlsx";
        let target_path = directory.path().join(target_file);

        let initial_spec = WorkbookSpec {
            worksheets: vec![table_to_worksheet_spec(&table()).unwrap()],
        };
        fs::write(
            &target_path,
            cemp_excel::workbook_to_buffer(&initial_spec).unwrap(),
        )
        .unwrap();

        let mut updated = table();
        updated.rows.push(TableRow {
            id: "R-2".into(),
            cells: vec![TableCell {
                value: TableCellValue::Integer(99),
                source: None,
            }],
        });

        let params = ExcelTablePreviewParams {
            output_file: target_file.into(),
            worksheet: "Schedule".into(),
            table: updated,
        };
        let preview = handle_excel_table_preview(directory.path(), &params).unwrap();

        let mut filesystem = InjectedExcelFileSystem {
            fail_replace_rename: true,
            fail_restore_rename: true,
            ..Default::default()
        };

        let error = handle_excel_table_apply_with_filesystem(
            directory.path(),
            &ExcelTableApplyParams {
                output_file: params.output_file,
                worksheet: params.worksheet,
                table: params.table,
                preview_token: preview.preview_token,
                approved: true,
                expected_project_revision: None,
            },
            &mut filesystem,
        )
        .unwrap_err();

        assert!(error.contains("recovery artifact preserved at"));
        assert!(error.contains("restoration failed"));
    }

    #[test]
    fn failure_injection_manifest_replace_failure_restores_original_target() {
        let directory = tempfile::tempdir().unwrap();
        handle_project_init(directory.path(), "TestProject", None).unwrap();

        let target_file = "schedule_manifest_fail.xlsx";
        let target_path = directory.path().join(target_file);

        let initial_spec = WorkbookSpec {
            worksheets: vec![table_to_worksheet_spec(&table()).unwrap()],
        };
        fs::write(
            &target_path,
            cemp_excel::workbook_to_buffer(&initial_spec).unwrap(),
        )
        .unwrap();
        let initial_digest = file_digest(&target_path).unwrap().0;

        let mut updated = table();
        updated.rows.push(TableRow {
            id: "R-2".into(),
            cells: vec![TableCell {
                value: TableCellValue::Integer(42),
                source: None,
            }],
        });

        let params = ExcelTablePreviewParams {
            output_file: target_file.into(),
            worksheet: "Schedule".into(),
            table: updated,
        };
        let preview = handle_excel_table_preview(directory.path(), &params).unwrap();

        let mut filesystem = InjectedExcelFileSystem {
            fail_manifest_replace: true,
            ..Default::default()
        };

        let error = handle_excel_table_apply_with_filesystem(
            directory.path(),
            &ExcelTableApplyParams {
                output_file: params.output_file,
                worksheet: params.worksheet,
                table: params.table,
                preview_token: preview.preview_token,
                approved: true,
                expected_project_revision: None,
            },
            &mut filesystem,
        )
        .unwrap_err();

        assert!(error.contains("previous workbook restored"));
        let post_digest = file_digest(&target_path).unwrap().0;
        assert_eq!(
            initial_digest, post_digest,
            "workbook was not restored after manifest failure!"
        );
    }

    #[test]
    fn manifest_replace_success_backup_cleanup_fail_stays_committed() {
        let directory = tempfile::tempdir().unwrap();
        handle_project_init(directory.path(), "TestProject", None).unwrap();

        let target_file = "schedule_manifest_cleanup.xlsx";
        let target_path = directory.path().join(target_file);

        let initial_spec = WorkbookSpec {
            worksheets: vec![table_to_worksheet_spec(&table()).unwrap()],
        };
        fs::write(
            &target_path,
            cemp_excel::workbook_to_buffer(&initial_spec).unwrap(),
        )
        .unwrap();

        let mut updated = table();
        updated.rows.push(TableRow {
            id: "R-2".into(),
            cells: vec![TableCell {
                value: TableCellValue::Integer(42),
                source: None,
            }],
        });

        let params = ExcelTablePreviewParams {
            output_file: target_file.into(),
            worksheet: "Schedule".into(),
            table: updated.clone(),
        };
        let preview = handle_excel_table_preview(directory.path(), &params).unwrap();

        let mut filesystem = InjectedExcelFileSystem {
            fail_manifest_cleanup: true,
            ..Default::default()
        };

        let report = handle_excel_table_apply_with_filesystem(
            directory.path(),
            &ExcelTableApplyParams {
                output_file: params.output_file,
                worksheet: params.worksheet,
                table: params.table,
                preview_token: preview.preview_token,
                approved: true,
                expected_project_revision: None,
            },
            &mut filesystem,
        )
        .unwrap();

        // Transaction is committed, not rolled back!
        assert!(report.committed);
        assert!(report.manifest_registered);
        assert!(!report.warnings.is_empty());
        assert!(report
            .warnings
            .iter()
            .any(|w| w.contains("backup cleanup failed")));
        assert!(!report.recovery_artifacts.is_empty());

        // Target workbook has the updated table!
        let read = handle_excel_read_table(
            directory.path(),
            &ExcelReadTableParams {
                input_file: target_file.into(),
                worksheet: Some("Schedule".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(read, updated);

        // Manifest artifact SHA-256 matches target file on disk!
        let (current_digest, _) = file_digest(&target_path).unwrap();
        let manifest_content = fs::read_to_string(directory.path().join("manifest.json")).unwrap();
        let manifest: cemp_project::manifest::ArtifactManifest =
            serde_json::from_str(&manifest_content).unwrap();
        let artifact = manifest
            .artifacts
            .iter()
            .find(|a| a.path == target_file)
            .unwrap();
        assert_eq!(artifact.sha256, current_digest);
    }

    #[test]
    fn workbook_backup_cleanup_fail_stays_committed() {
        let directory = tempfile::tempdir().unwrap();
        handle_project_init(directory.path(), "TestProject", None).unwrap();

        let target_file = "schedule_wb_cleanup.xlsx";
        let target_path = directory.path().join(target_file);

        let initial_spec = WorkbookSpec {
            worksheets: vec![table_to_worksheet_spec(&table()).unwrap()],
        };
        fs::write(
            &target_path,
            cemp_excel::workbook_to_buffer(&initial_spec).unwrap(),
        )
        .unwrap();

        let mut updated = table();
        updated.rows.push(TableRow {
            id: "R-2".into(),
            cells: vec![TableCell {
                value: TableCellValue::Integer(77),
                source: None,
            }],
        });

        let params = ExcelTablePreviewParams {
            output_file: target_file.into(),
            worksheet: "Schedule".into(),
            table: updated.clone(),
        };
        let preview = handle_excel_table_preview(directory.path(), &params).unwrap();

        let mut filesystem = InjectedExcelFileSystem {
            fail_workbook_backup_cleanup: true,
            ..Default::default()
        };

        let report = handle_excel_table_apply_with_filesystem(
            directory.path(),
            &ExcelTableApplyParams {
                output_file: params.output_file,
                worksheet: params.worksheet,
                table: params.table,
                preview_token: preview.preview_token,
                approved: true,
                expected_project_revision: None,
            },
            &mut filesystem,
        )
        .unwrap();

        // Transaction is committed, not rolled back!
        assert!(report.committed);
        assert!(!report.warnings.is_empty());
        assert!(report
            .warnings
            .iter()
            .any(|w| w.contains("backup cleanup failed")));
        assert!(!report.recovery_artifacts.is_empty());

        // Target workbook has the updated table!
        let read = handle_excel_read_table(
            directory.path(),
            &ExcelReadTableParams {
                input_file: target_file.into(),
                worksheet: Some("Schedule".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(read, updated);
    }

    #[test]
    fn backup_path_collision_protection_no_clobber() {
        let directory = tempfile::tempdir().unwrap();
        let source_path = directory.path().join("data.xlsx");
        fs::write(&source_path, b"original-content").unwrap();

        let mut fs = StandardExcelFileSystem;
        let backup1 = fs.backup_file(&source_path, "backup").unwrap();
        assert!(backup1.exists());
        assert_eq!(fs::read(&backup1).unwrap(), b"original-content");

        // Recreate data.xlsx
        fs::write(&source_path, b"modified-content").unwrap();

        // Perform another backup - must produce a new unique file without clobbering backup1
        let backup2 = fs.backup_file(&source_path, "backup").unwrap();
        assert_ne!(backup1, backup2);
        assert!(backup1.exists());
        assert!(backup2.exists());
        assert_eq!(fs::read(&backup1).unwrap(), b"original-content");
        assert_eq!(fs::read(&backup2).unwrap(), b"modified-content");
    }

    #[test]
    fn preview_calculates_real_row_diff() {
        let directory = tempfile::tempdir().unwrap();
        let target_file = "diff.xlsx";
        let target_path = directory.path().join(target_file);

        let initial_table = EngineeringTable {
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
            rows: vec![
                TableRow {
                    id: "R-1".into(),
                    cells: vec![TableCell {
                        value: TableCellValue::Integer(10),
                        source: None,
                    }],
                },
                TableRow {
                    id: "R-2".into(),
                    cells: vec![TableCell {
                        value: TableCellValue::Integer(20),
                        source: None,
                    }],
                },
                TableRow {
                    id: "R-3".into(),
                    cells: vec![TableCell {
                        value: TableCellValue::Integer(30),
                        source: None,
                    }],
                },
            ],
        };

        let initial_spec = WorkbookSpec {
            worksheets: vec![table_to_worksheet_spec(&initial_table).unwrap()],
        };
        fs::write(
            &target_path,
            cemp_excel::workbook_to_buffer(&initial_spec).unwrap(),
        )
        .unwrap();

        // New table:
        // R-1 -> count=10 (unchanged)
        // R-2 -> count=25 (modified)
        // R-4 -> count=40 (added)
        // R-3 -> deleted (not present)
        let updated_table = EngineeringTable {
            definition: initial_table.definition.clone(),
            rows: vec![
                TableRow {
                    id: "R-1".into(),
                    cells: vec![TableCell {
                        value: TableCellValue::Integer(10),
                        source: None,
                    }],
                },
                TableRow {
                    id: "R-2".into(),
                    cells: vec![TableCell {
                        value: TableCellValue::Integer(25),
                        source: None,
                    }],
                },
                TableRow {
                    id: "R-4".into(),
                    cells: vec![TableCell {
                        value: TableCellValue::Integer(40),
                        source: None,
                    }],
                },
            ],
        };

        let params = ExcelTablePreviewParams {
            output_file: target_file.into(),
            worksheet: "Schedule".into(),
            table: updated_table,
        };

        let preview = handle_excel_table_preview(directory.path(), &params).unwrap();
        assert_eq!(preview.operation, "Update");
        assert_eq!(preview.unchanged_rows, 1);
        assert_eq!(preview.modified_rows, 1);
        assert_eq!(preview.added_rows, 1);
        assert_eq!(preview.deleted_rows, 1);
        assert_eq!(preview.added_or_modified_rows, 2);
    }

    #[test]
    fn toctou_pre_replacement_modification_aborts() {
        let directory = tempfile::tempdir().unwrap();
        let target_file = "schedule_toctou.xlsx";
        let target_path = directory.path().join(target_file);

        let initial_spec = WorkbookSpec {
            worksheets: vec![table_to_worksheet_spec(&table()).unwrap()],
        };
        fs::write(
            &target_path,
            cemp_excel::workbook_to_buffer(&initial_spec).unwrap(),
        )
        .unwrap();

        let params = ExcelTablePreviewParams {
            output_file: target_file.into(),
            worksheet: "Schedule".into(),
            table: table(),
        };
        let preview = handle_excel_table_preview(directory.path(), &params).unwrap();

        // Concurrently modify target file before apply
        fs::write(&target_path, b"malicious concurrent edit").unwrap();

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
        assert_eq!(
            fs::read(&target_path).unwrap(),
            b"malicious concurrent edit"
        );
    }

    #[test]
    fn failure_injection_backup_digest_calc_failure_restores_original() {
        let directory = tempfile::tempdir().unwrap();
        let target_file = "schedule_backup_fail.xlsx";
        let target_path = directory.path().join(target_file);

        let initial_spec = WorkbookSpec {
            worksheets: vec![table_to_worksheet_spec(&table()).unwrap()],
        };
        fs::write(
            &target_path,
            cemp_excel::workbook_to_buffer(&initial_spec).unwrap(),
        )
        .unwrap();
        let initial_digest = file_digest(&target_path).unwrap().0;

        let params = ExcelTablePreviewParams {
            output_file: target_file.into(),
            worksheet: "Schedule".into(),
            table: table(),
        };
        let preview = handle_excel_table_preview(directory.path(), &params).unwrap();

        let mut filesystem = InjectedExcelFileSystem {
            fail_backup_digest: true,
            ..Default::default()
        };

        let apply_params = ExcelTableApplyParams {
            output_file: target_file.into(),
            worksheet: "Schedule".into(),
            table: table(),
            preview_token: preview.preview_token,
            approved: true,
            expected_project_revision: None,
        };

        let error = handle_excel_table_apply_with_filesystem(
            directory.path(),
            &apply_params,
            &mut filesystem,
        )
        .unwrap_err();

        assert!(error.contains("backup digest calculation failed"));
        assert!(error.contains("original workbook restored"));
        assert_eq!(file_digest(&target_path).unwrap().0, initial_digest);
    }

    #[test]
    fn failure_injection_backup_digest_calc_failure_and_restore_failure_preserves_recovery_artifact(
    ) {
        let directory = tempfile::tempdir().unwrap();
        let target_file = "schedule_backup_fail_restore_fail.xlsx";
        let target_path = directory.path().join(target_file);

        let initial_spec = WorkbookSpec {
            worksheets: vec![table_to_worksheet_spec(&table()).unwrap()],
        };
        fs::write(
            &target_path,
            cemp_excel::workbook_to_buffer(&initial_spec).unwrap(),
        )
        .unwrap();
        let initial_digest = file_digest(&target_path).unwrap().0;

        let params = ExcelTablePreviewParams {
            output_file: target_file.into(),
            worksheet: "Schedule".into(),
            table: table(),
        };
        let preview = handle_excel_table_preview(directory.path(), &params).unwrap();

        let mut filesystem = InjectedExcelFileSystem {
            fail_backup_digest: true,
            fail_restore_rename: true,
            ..Default::default()
        };

        let apply_params = ExcelTableApplyParams {
            output_file: target_file.into(),
            worksheet: "Schedule".into(),
            table: table(),
            preview_token: preview.preview_token,
            approved: true,
            expected_project_revision: None,
        };

        let error = handle_excel_table_apply_with_filesystem(
            directory.path(),
            &apply_params,
            &mut filesystem,
        )
        .unwrap_err();

        assert!(error.contains("backup digest calculation failed"));
        assert!(error.contains("recovery artifact preserved at '"));
        assert!(error.contains("restoration failed"));

        let start = error.find("preserved at '").unwrap() + "preserved at '".len();
        let end = error[start..].find('\'').unwrap() + start;
        let recovery_path = PathBuf::from(&error[start..end]);

        assert!(recovery_path.exists());
        assert_eq!(file_digest(&recovery_path).unwrap().0, initial_digest);
    }

    #[test]
    fn failure_injection_backup_digest_mismatch_restores_original() {
        let directory = tempfile::tempdir().unwrap();
        let target_file = "schedule_backup_mismatch.xlsx";
        let target_path = directory.path().join(target_file);

        let initial_spec = WorkbookSpec {
            worksheets: vec![table_to_worksheet_spec(&table()).unwrap()],
        };
        fs::write(
            &target_path,
            cemp_excel::workbook_to_buffer(&initial_spec).unwrap(),
        )
        .unwrap();
        let initial_digest = file_digest(&target_path).unwrap().0;

        let params = ExcelTablePreviewParams {
            output_file: target_file.into(),
            worksheet: "Schedule".into(),
            table: table(),
        };
        let preview = handle_excel_table_preview(directory.path(), &params).unwrap();

        let mut filesystem = InjectedExcelFileSystem {
            corrupt_backup_digest: true,
            ..Default::default()
        };

        let apply_params = ExcelTableApplyParams {
            output_file: target_file.into(),
            worksheet: "Schedule".into(),
            table: table(),
            preview_token: preview.preview_token,
            approved: true,
            expected_project_revision: None,
        };

        let error = handle_excel_table_apply_with_filesystem(
            directory.path(),
            &apply_params,
            &mut filesystem,
        )
        .unwrap_err();

        assert!(error.contains("backup digest mismatch"));
        assert!(error.contains("original workbook restored"));
        assert_eq!(file_digest(&target_path).unwrap().0, initial_digest);
    }

    #[test]
    fn failure_injection_backup_digest_mismatch_and_restore_failure_preserves_recovery_artifact() {
        let directory = tempfile::tempdir().unwrap();
        let target_file = "schedule_backup_mismatch_restore_fail.xlsx";
        let target_path = directory.path().join(target_file);

        let initial_spec = WorkbookSpec {
            worksheets: vec![table_to_worksheet_spec(&table()).unwrap()],
        };
        fs::write(
            &target_path,
            cemp_excel::workbook_to_buffer(&initial_spec).unwrap(),
        )
        .unwrap();
        let initial_digest = file_digest(&target_path).unwrap().0;

        let params = ExcelTablePreviewParams {
            output_file: target_file.into(),
            worksheet: "Schedule".into(),
            table: table(),
        };
        let preview = handle_excel_table_preview(directory.path(), &params).unwrap();

        let mut filesystem = InjectedExcelFileSystem {
            corrupt_backup_digest: true,
            fail_restore_rename: true,
            ..Default::default()
        };

        let apply_params = ExcelTableApplyParams {
            output_file: target_file.into(),
            worksheet: "Schedule".into(),
            table: table(),
            preview_token: preview.preview_token,
            approved: true,
            expected_project_revision: None,
        };

        let error = handle_excel_table_apply_with_filesystem(
            directory.path(),
            &apply_params,
            &mut filesystem,
        )
        .unwrap_err();

        assert!(error.contains("backup digest mismatch"));
        assert!(error.contains("recovery artifact preserved at '"));
        assert!(error.contains("restoration failed"));

        let start = error.find("preserved at '").unwrap() + "preserved at '".len();
        let end = error[start..].find('\'').unwrap() + start;
        let recovery_path = PathBuf::from(&error[start..end]);

        assert!(recovery_path.exists());
        assert_eq!(file_digest(&recovery_path).unwrap().0, initial_digest);
    }

    #[test]
    fn preview_handles_unreadable_existing_workbook_safely() {
        let directory = tempfile::tempdir().unwrap();
        let target_file = "corrupt_existing.xlsx";
        let target_path = directory.path().join(target_file);

        fs::write(&target_path, b"not a valid zip or excel file").unwrap();

        let params = ExcelTablePreviewParams {
            output_file: target_file.into(),
            worksheet: "Schedule".into(),
            table: table(),
        };

        let preview = handle_excel_table_preview(directory.path(), &params).unwrap();
        assert_eq!(preview.diff_status, "WorkbookUnavailable");
        assert!(preview.diff_diagnostic.is_some());
        assert_eq!(preview.added_rows, 0);
        assert_eq!(preview.modified_rows, 0);
        assert_eq!(preview.unchanged_rows, 0);
        assert_eq!(preview.deleted_rows, 0);
        assert_eq!(preview.added_or_modified_rows, 0);
        assert!(!preview.preservation_safe);
    }

    #[test]
    fn preview_handles_unmanaged_worksheet_safely() {
        let directory = tempfile::tempdir().unwrap();
        let target_file = "unmanaged_sheet.xlsx";
        let target_path = directory.path().join(target_file);

        let unmanaged_spec = cemp_excel::WorkbookSpec {
            worksheets: vec![cemp_excel::WorksheetSpec {
                name: "Schedule".into(),
                rows: vec![
                    vec![cemp_excel::CellValue::Text("Ordinary Header".into())],
                    vec![cemp_excel::CellValue::Text("Ordinary Data".into())],
                ],
            }],
        };
        fs::write(
            &target_path,
            cemp_excel::workbook_to_buffer(&unmanaged_spec).unwrap(),
        )
        .unwrap();

        let params = ExcelTablePreviewParams {
            output_file: target_file.into(),
            worksheet: "Schedule".into(),
            table: table(),
        };

        let preview = handle_excel_table_preview(directory.path(), &params).unwrap();
        assert_eq!(preview.diff_status, "WorksheetUnmanaged");
        assert!(preview
            .diff_diagnostic
            .as_ref()
            .unwrap()
            .contains("not a CEMP-managed engineering table"));
        assert_eq!(preview.added_rows, 0);
        assert_eq!(preview.modified_rows, 0);
        assert_eq!(preview.unchanged_rows, 0);
        assert_eq!(preview.deleted_rows, 0);
        assert_eq!(preview.added_or_modified_rows, 0);
    }

    #[test]
    fn preview_handles_invalid_table_metadata_safely() {
        let directory = tempfile::tempdir().unwrap();
        let target_file = "invalid_meta.xlsx";
        let target_path = directory.path().join(target_file);

        let invalid_meta_spec = cemp_excel::WorkbookSpec {
            worksheets: vec![cemp_excel::WorksheetSpec {
                name: "Schedule".into(),
                rows: vec![vec![
                    cemp_excel::CellValue::Text("__cemp_metadata".into()),
                    cemp_excel::CellValue::Text("{invalid json".into()),
                ]],
            }],
        };
        fs::write(
            &target_path,
            cemp_excel::workbook_to_buffer(&invalid_meta_spec).unwrap(),
        )
        .unwrap();

        let params = ExcelTablePreviewParams {
            output_file: target_file.into(),
            worksheet: "Schedule".into(),
            table: table(),
        };

        let preview = handle_excel_table_preview(directory.path(), &params).unwrap();
        assert_eq!(preview.diff_status, "InvalidTableMetadata");
        assert!(preview
            .diff_diagnostic
            .as_ref()
            .unwrap()
            .contains("invalid table metadata"));
        assert_eq!(preview.added_rows, 0);
        assert_eq!(preview.modified_rows, 0);
        assert_eq!(preview.unchanged_rows, 0);
        assert_eq!(preview.deleted_rows, 0);
        assert_eq!(preview.added_or_modified_rows, 0);
    }

    #[test]
    fn preview_new_file_and_new_worksheet_status() {
        let directory = tempfile::tempdir().unwrap();

        // 1. Brand new file
        let params_new_file = ExcelTablePreviewParams {
            output_file: "new_file.xlsx".into(),
            worksheet: "Schedule".into(),
            table: table(),
        };
        let preview1 = handle_excel_table_preview(directory.path(), &params_new_file).unwrap();
        assert_eq!(preview1.diff_status, "NewFile");
        assert!(preview1.diff_diagnostic.is_none());
        assert_eq!(preview1.added_rows, table().rows.len());

        // Create workbook with "Schedule"
        let spec = WorkbookSpec {
            worksheets: vec![table_to_worksheet_spec(&table()).unwrap()],
        };
        fs::write(
            directory.path().join("existing.xlsx"),
            cemp_excel::workbook_to_buffer(&spec).unwrap(),
        )
        .unwrap();

        // 2. New worksheet in existing workbook
        let mut new_table = table();
        new_table.definition.worksheet = "NewSheet".into();
        let params_new_sheet = ExcelTablePreviewParams {
            output_file: "existing.xlsx".into(),
            worksheet: "NewSheet".into(),
            table: new_table.clone(),
        };
        let preview2 = handle_excel_table_preview(directory.path(), &params_new_sheet).unwrap();
        assert_eq!(preview2.diff_status, "NewWorksheet");
        assert!(preview2.diff_diagnostic.is_none());
        assert_eq!(preview2.added_rows, new_table.rows.len());
    }
}
