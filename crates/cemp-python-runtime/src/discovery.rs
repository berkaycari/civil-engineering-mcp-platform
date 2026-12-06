//! Deterministic, cross-platform Python interpreter discovery and bounded environment probing.

use crate::error::{codes, PythonDiagnosticSeverity, PythonRuntimeError, PythonWorkerDiagnostic};
use crate::protocol::{
    PythonWorkerLimits, PYTHON_WORKER_PROTOCOL_VERSION, SUPPORTED_PYTHON_MAX_EXCL_MAJOR,
    SUPPORTED_PYTHON_MAX_EXCL_MINOR, SUPPORTED_PYTHON_MAX_EXCL_PATCH, SUPPORTED_PYTHON_MIN_MAJOR,
    SUPPORTED_PYTHON_MIN_MINOR, SUPPORTED_PYTHON_MIN_PATCH,
};
use cemp_adapter_api::CEMP_WORKER_PROTOCOL_ID;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

/// Parsed semantic Python version (`major.minor.patch`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PythonVersion {
    pub major: u16,
    pub minor: u16,
    pub patch: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub releaselevel: Option<String>,
}

impl PythonVersion {
    pub fn new(major: u16, minor: u16, patch: u16) -> Self {
        Self {
            major,
            minor,
            patch,
            releaselevel: None,
        }
    }

    pub fn parse(raw: &str) -> Result<Self, PythonRuntimeError> {
        let trimmed = raw.trim();
        let mut parts = trimmed.split('.');
        let major_s = parts.next().ok_or_else(|| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_PROBE_FAILED,
                format!("Invalid Python version string '{}'", raw),
                false,
                None,
            )
        })?;
        let minor_s = parts.next().ok_or_else(|| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_PROBE_FAILED,
                format!("Invalid Python version string '{}'", raw),
                false,
                None,
            )
        })?;
        let patch_s = parts.next().unwrap_or("0");
        let numeric_patch: String = patch_s.chars().take_while(|c| c.is_ascii_digit()).collect();
        let major = major_s.parse::<u16>().map_err(|_| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_PROBE_FAILED,
                format!("Invalid major version in '{}'", raw),
                false,
                None,
            )
        })?;
        let minor = minor_s.parse::<u16>().map_err(|_| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_PROBE_FAILED,
                format!("Invalid minor version in '{}'", raw),
                false,
                None,
            )
        })?;
        let patch = if numeric_patch.is_empty() {
            0
        } else {
            numeric_patch.parse::<u16>().map_err(|_| {
                PythonRuntimeError::new(
                    codes::ERR_PYTHON_PROBE_FAILED,
                    format!("Invalid patch version in '{}'", raw),
                    false,
                    None,
                )
            })?
        };
        Ok(Self {
            major,
            minor,
            patch,
            releaselevel: None,
        })
    }

    pub fn as_tuple(&self) -> (u16, u16, u16) {
        (self.major, self.minor, self.patch)
    }

    /// Returns true if `min_inclusive <= self < max_exclusive`.
    pub fn satisfies_range(&self, min_inclusive: &Self, max_exclusive: &Self) -> bool {
        let t = self.as_tuple();
        t >= min_inclusive.as_tuple() && t < max_exclusive.as_tuple()
    }
}

impl fmt::Display for PythonVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Source profile describing how a Python interpreter was discovered and approved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PythonRuntimeProfile {
    ManagedVenv,
    ConfiguredSystem,
    ExplicitProject,
    VendorProvided,
}

/// Verified metadata returned by `cemp_python_worker.probe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PythonInterpreter {
    pub executable: PathBuf,
    pub canonical_executable: PathBuf,
    pub sys_executable: PathBuf,
    pub version: PythonVersion,
    pub implementation: String,
    pub os: String,
    pub arch: String,
    pub is_venv: bool,
    pub isolated_mode: bool,
    pub prefix: PathBuf,
    pub base_prefix: PathBuf,
    pub profile: PythonRuntimeProfile,
    #[serde(default)]
    pub packages: BTreeMap<String, String>,
}

/// Structured record for every interpreter candidate evaluated during discovery.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct InterpreterCandidateReport {
    pub candidate_path: String,
    pub profile: PythonRuntimeProfile,
    pub accepted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rejection_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected_version: Option<String>,
}

/// Trusted host-side configuration for Python interpreter discovery and runtime boundaries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PythonRuntimeConfig {
    /// Explicitly configured interpreter binary path (trusted host/project config, never MCP client input).
    pub explicit_interpreter: Option<PathBuf>,
    /// Managed virtual environment root directories searched in order.
    pub managed_venv_dirs: Vec<PathBuf>,
    /// Trusted Python worker package root (`workers/python-runtime`).
    pub worker_root: PathBuf,
    /// Optional explicit probe script path; defaults to `<worker_root>/cemp_python_worker/probe.py`.
    pub probe_script_path: Option<PathBuf>,
    /// Minimum inclusive Python version (`3.12.0`).
    pub min_version: PythonVersion,
    /// Maximum exclusive Python version (`3.16.0`).
    pub max_version_exclusive: PythonVersion,
    /// Vendor-specific runtimes (only evaluated when `allow_vendor_runtime == true`).
    pub allow_vendor_runtime: bool,
    pub vendor_interpreters: Vec<PathBuf>,
    /// Whether executing Python worker operations is enabled.
    pub allow_execution: bool,
    /// Resource and timeout limits.
    pub limits: PythonWorkerLimits,
    /// Optional host-pinned SHA-256 manifest mapping worker relative paths (`run_worker.py`,
    /// `cemp_python_worker/...`) to expected lowercase hex digests.
    #[serde(default)]
    pub expected_worker_sha256: Option<BTreeMap<String, String>>,
    /// Optional workspace-contained root directory used for v1.1 artifact-file reference transport.
    #[serde(default)]
    pub artifact_staging_root: Option<PathBuf>,
}

impl Default for PythonRuntimeConfig {
    fn default() -> Self {
        Self::for_worker_root(PathBuf::from("workers/python-runtime"))
    }
}

impl PythonRuntimeConfig {
    pub fn for_worker_root(worker_root: impl Into<PathBuf>) -> Self {
        let root = worker_root.into();
        let default_venv = root.join(".venv");
        Self {
            explicit_interpreter: None,
            managed_venv_dirs: vec![default_venv],
            worker_root: root,
            probe_script_path: None,
            min_version: PythonVersion::new(
                SUPPORTED_PYTHON_MIN_MAJOR,
                SUPPORTED_PYTHON_MIN_MINOR,
                SUPPORTED_PYTHON_MIN_PATCH,
            ),
            max_version_exclusive: PythonVersion::new(
                SUPPORTED_PYTHON_MAX_EXCL_MAJOR,
                SUPPORTED_PYTHON_MAX_EXCL_MINOR,
                SUPPORTED_PYTHON_MAX_EXCL_PATCH,
            ),
            allow_vendor_runtime: false,
            vendor_interpreters: Vec::new(),
            allow_execution: true,
            limits: PythonWorkerLimits::default(),
            expected_worker_sha256: None,
            artifact_staging_root: None,
        }
    }

    pub fn effective_probe_script(&self) -> PathBuf {
        self.probe_script_path
            .clone()
            .unwrap_or_else(|| self.worker_root.join("cemp_python_worker").join("probe.py"))
    }

    pub fn worker_entrypoint_script(&self) -> PathBuf {
        self.worker_root.join("run_worker.py")
    }
}

/// Summary report describing discovered runtime status (suitable for MCP inspection).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PythonRuntimeInfo {
    pub available: bool,
    pub selected_interpreter: Option<PythonInterpreter>,
    pub worker_root_exists: bool,
    pub worker_root: Option<String>,
    pub protocol_version: String,
    pub ipc_protocol: String,
    pub execution_enabled: bool,
    pub supported_version_range: String,
    pub candidates_checked: Vec<InterpreterCandidateReport>,
    pub discovery_diagnostics: Vec<PythonWorkerDiagnostic>,
}

#[derive(Debug, Deserialize)]
struct ProbeOutputPayload {
    schema_version: String,
    sys_executable: String,
    version: String,
    version_info: ProbeVersionInfo,
    implementation: String,
    os: String,
    arch: String,
    is_venv: bool,
    isolated_mode: bool,
    prefix: String,
    base_prefix: String,
    #[serde(default)]
    packages: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
struct ProbeVersionInfo {
    major: u16,
    minor: u16,
    micro: u16,
    releaselevel: Option<String>,
}

/// Validates that an executable path is not a shell, has no parent traversal (`..`),
/// and is not a Windows Store execution alias stub.
pub fn validate_candidate_executable_path(path: &Path) -> Result<PathBuf, PythonRuntimeError> {
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(PythonRuntimeError::new(
            codes::ERR_PYTHON_PATH_POLICY_VIOLATION,
            format!(
                "Path traversal ('..') is forbidden in interpreter path '{}'",
                path.display()
            ),
            false,
            None,
        ));
    }

    let path_lower = path.to_string_lossy().to_ascii_lowercase();
    if path_lower.contains("\\windowsapps\\") || path_lower.contains("/windowsapps/") {
        return Err(PythonRuntimeError::new(
            codes::ERR_PYTHON_PROBE_FAILED,
            format!(
                "Rejected Windows Store alias stub path '{}'",
                path.display()
            ),
            false,
            Some("Install standard Python 3.12+ or configure CEMP's managed .venv."),
        ));
    }

    let file_name = path_lower.rsplit(['/', '\\']).next().unwrap_or("");

    let forbidden_shells = [
        "cmd",
        "cmd.exe",
        "powershell",
        "powershell.exe",
        "pwsh",
        "pwsh.exe",
        "sh",
        "bash",
        "zsh",
        "ash",
        "dash",
        "ksh",
    ];
    if forbidden_shells.contains(&file_name)
        || path_lower.ends_with(".bat")
        || path_lower.ends_with(".cmd")
        || path_lower.ends_with(".ps1")
        || path_lower.ends_with(".sh")
    {
        return Err(PythonRuntimeError::new(
            codes::ERR_PYTHON_PATH_POLICY_VIOLATION,
            format!(
                "Shell or script '{}' cannot be used as Python interpreter",
                path.display()
            ),
            false,
            None,
        ));
    }

    if !path.exists() {
        return Err(PythonRuntimeError::new(
            codes::ERR_PYTHON_INTERPRETER_NOT_FOUND,
            format!("Interpreter path '{}' does not exist", path.display()),
            false,
            None,
        ));
    }

    let canonical = std::fs::canonicalize(path).map_err(|e| {
        PythonRuntimeError::new(
            codes::ERR_PYTHON_PROBE_FAILED,
            format!("Failed to canonicalize '{}': {}", path.display(), e),
            false,
            None,
        )
    })?;

    let meta = std::fs::metadata(&canonical).map_err(|e| {
        PythonRuntimeError::new(
            codes::ERR_PYTHON_PROBE_FAILED,
            format!("Failed to stat '{}': {}", canonical.display(), e),
            false,
            None,
        )
    })?;
    if !meta.is_file() {
        return Err(PythonRuntimeError::new(
            codes::ERR_PYTHON_PROBE_FAILED,
            format!(
                "Interpreter '{}' is not a regular file",
                canonical.display()
            ),
            false,
            None,
        ));
    }

    Ok(canonical)
}

/// Builds the minimal sanitized environment map for child Python processes (`env_clear()` baseline).
pub fn minimal_isolated_python_env() -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    #[cfg(windows)]
    let keys = ["SystemRoot", "SYSTEMROOT", "WINDIR", "TEMP", "TMP"];
    #[cfg(not(windows))]
    let keys = ["TMPDIR", "LANG", "LC_ALL"];

    for key in keys {
        if let Ok(val) = std::env::var(key) {
            if !val.trim().is_empty() {
                env.insert(key.to_string(), val);
            }
        }
    }
    env.insert("PYTHONUTF8".to_string(), "1".to_string());
    env.insert("PYTHONIOENCODING".to_string(), "utf-8".to_string());
    env.insert("PYTHONDONTWRITEBYTECODE".to_string(), "1".to_string());
    env
}

/// Cross-platform deterministic Python interpreter resolver.
pub struct InterpreterDiscovery;

impl InterpreterDiscovery {
    /// Discovers candidates in deterministic precedence order, probes each safely with `-I`,
    /// and selects the first matching interpreter in the configured version range.
    pub async fn discover(config: &PythonRuntimeConfig) -> PythonRuntimeInfo {
        let candidates = Self::collect_candidates(config);
        Self::discover_with_candidates(config, candidates, true).await
    }

    /// Discovers ONLY explicit or approved vendor interpreters (without system `PATH` fallback).
    /// Fails closed if `config.allow_vendor_runtime == false` and no explicit interpreter is set.
    pub async fn discover_vendor_only(config: &PythonRuntimeConfig) -> PythonRuntimeInfo {
        let mut candidates = Vec::new();
        if let Some(explicit) = &config.explicit_interpreter {
            candidates.push((explicit.clone(), PythonRuntimeProfile::ExplicitProject));
        }
        if config.allow_vendor_runtime {
            for vendor_exe in &config.vendor_interpreters {
                candidates.push((vendor_exe.clone(), PythonRuntimeProfile::VendorProvided));
            }
        }
        Self::discover_with_candidates(config, candidates, false).await
    }

    async fn discover_with_candidates(
        config: &PythonRuntimeConfig,
        candidates: Vec<(PathBuf, PythonRuntimeProfile)>,
        require_python_worker_tree: bool,
    ) -> PythonRuntimeInfo {
        let supported_range = format!(
            ">={}, <{}",
            config.min_version, config.max_version_exclusive
        );
        let worker_root_canonical = std::fs::canonicalize(&config.worker_root).ok();
        let worker_root_exists = worker_root_canonical
            .as_ref()
            .map(|p| p.join("run_worker.py").is_file())
            .unwrap_or(false);
        let probe_script = config.effective_probe_script();

        let mut diagnostics = Vec::new();
        let mut reports = Vec::new();

        if let Err(err) = config.limits.validate() {
            diagnostics.push(err.to_diagnostic());
            return PythonRuntimeInfo {
                available: false,
                selected_interpreter: None,
                worker_root_exists,
                worker_root: worker_root_canonical.map(|p| p.display().to_string()),
                protocol_version: PYTHON_WORKER_PROTOCOL_VERSION.to_string(),
                ipc_protocol: CEMP_WORKER_PROTOCOL_ID.to_string(),
                execution_enabled: config.allow_execution,
                supported_version_range: supported_range,
                candidates_checked: reports,
                discovery_diagnostics: diagnostics,
            };
        }

        if !probe_script.is_file() {
            diagnostics.push(
                PythonWorkerDiagnostic::new(
                    codes::ERR_PYTHON_WORKER_NOT_FOUND,
                    PythonDiagnosticSeverity::Error,
                    format!(
                        "Trusted probe script missing at '{}'",
                        probe_script.display()
                    ),
                )
                .with_recovery_hint("Verify workers/python-runtime installation is complete."),
            );
            return PythonRuntimeInfo {
                available: false,
                selected_interpreter: None,
                worker_root_exists,
                worker_root: worker_root_canonical.map(|p| p.display().to_string()),
                protocol_version: PYTHON_WORKER_PROTOCOL_VERSION.to_string(),
                ipc_protocol: CEMP_WORKER_PROTOCOL_ID.to_string(),
                execution_enabled: config.allow_execution,
                supported_version_range: supported_range,
                candidates_checked: reports,
                discovery_diagnostics: diagnostics,
            };
        }

        let probe_canonical = match std::fs::canonicalize(&probe_script) {
            Ok(p) => p,
            Err(e) => {
                diagnostics.push(PythonWorkerDiagnostic::new(
                    codes::ERR_PYTHON_PROBE_FAILED,
                    PythonDiagnosticSeverity::Error,
                    format!("Failed to canonicalize probe script: {}", e),
                ));
                return PythonRuntimeInfo {
                    available: false,
                    selected_interpreter: None,
                    worker_root_exists,
                    worker_root: worker_root_canonical.map(|p| p.display().to_string()),
                    protocol_version: PYTHON_WORKER_PROTOCOL_VERSION.to_string(),
                    ipc_protocol: CEMP_WORKER_PROTOCOL_ID.to_string(),
                    execution_enabled: config.allow_execution,
                    supported_version_range: supported_range,
                    candidates_checked: reports,
                    discovery_diagnostics: diagnostics,
                };
            }
        };

        if let Some(root_canon) = &worker_root_canonical {
            if config.probe_script_path.is_none() && !probe_canonical.starts_with(root_canon) {
                diagnostics.push(PythonWorkerDiagnostic::new(
                    codes::ERR_PYTHON_PATH_POLICY_VIOLATION,
                    PythonDiagnosticSeverity::Error,
                    "Probe script symlink escapes trusted worker_root",
                ));
                return PythonRuntimeInfo {
                    available: false,
                    selected_interpreter: None,
                    worker_root_exists: false,
                    worker_root: Some(root_canon.display().to_string()),
                    protocol_version: PYTHON_WORKER_PROTOCOL_VERSION.to_string(),
                    ipc_protocol: CEMP_WORKER_PROTOCOL_ID.to_string(),
                    execution_enabled: config.allow_execution,
                    supported_version_range: supported_range,
                    candidates_checked: reports,
                    discovery_diagnostics: diagnostics,
                };
            }
            if require_python_worker_tree || worker_root_exists {
                if let Err(err) = crate::verify_worker_tree_containment(
                    &config.worker_root,
                    config.expected_worker_sha256.as_ref(),
                ) {
                    diagnostics.push(PythonWorkerDiagnostic::new(
                        err.code,
                        PythonDiagnosticSeverity::Error,
                        err.message,
                    ));
                    return PythonRuntimeInfo {
                        available: false,
                        selected_interpreter: None,
                        worker_root_exists: false,
                        worker_root: Some(root_canon.display().to_string()),
                        protocol_version: PYTHON_WORKER_PROTOCOL_VERSION.to_string(),
                        ipc_protocol: CEMP_WORKER_PROTOCOL_ID.to_string(),
                        execution_enabled: config.allow_execution,
                        supported_version_range: supported_range,
                        candidates_checked: reports,
                        discovery_diagnostics: diagnostics,
                    };
                }
            }
        }

        let mut seen_canonical = HashSet::new();
        let mut selected: Option<PythonInterpreter> = None;

        for (raw_path, profile) in candidates {
            let validated_path = match validate_candidate_executable_path(&raw_path) {
                Ok(c) => c,
                Err(err) => {
                    reports.push(InterpreterCandidateReport {
                        candidate_path: raw_path.display().to_string(),
                        profile,
                        accepted: false,
                        rejection_code: Some(err.code.clone()),
                        reason: Some(err.message.clone()),
                        detected_version: None,
                    });
                    continue;
                }
            };

            if !seen_canonical.insert((validated_path.clone(), profile)) {
                continue;
            }

            match Self::probe_candidate(&validated_path, &probe_canonical, profile, config).await {
                Ok(interp) => {
                    reports.push(InterpreterCandidateReport {
                        candidate_path: validated_path.display().to_string(),
                        profile,
                        accepted: true,
                        rejection_code: None,
                        reason: None,
                        detected_version: Some(interp.version.to_string()),
                    });
                    if selected.is_none() {
                        selected = Some(interp);
                        break;
                    }
                }
                Err(err) => {
                    reports.push(InterpreterCandidateReport {
                        candidate_path: validated_path.display().to_string(),
                        profile,
                        accepted: false,
                        rejection_code: Some(err.code.clone()),
                        reason: Some(err.message.clone()),
                        detected_version: None,
                    });
                }
            }
        }

        if selected.is_none() {
            diagnostics.push(
                PythonWorkerDiagnostic::new(
                    codes::ERR_PYTHON_INTERPRETER_NOT_FOUND,
                    PythonDiagnosticSeverity::Warning,
                    format!(
                        "No compatible Python interpreter ({}) was found across {} checked candidate(s).",
                        supported_range,
                        reports.len()
                    ),
                )
                .with_recovery_hint(
                    "Configure CEMP_PYTHON_EXECUTABLE, set up workers/python-runtime/.venv with `uv sync`, or install Python 3.12+.",
                ),
            );
        }

        PythonRuntimeInfo {
            available: selected.is_some() && worker_root_exists,
            selected_interpreter: selected,
            worker_root_exists,
            worker_root: worker_root_canonical.map(|p| p.display().to_string()),
            protocol_version: PYTHON_WORKER_PROTOCOL_VERSION.to_string(),
            ipc_protocol: CEMP_WORKER_PROTOCOL_ID.to_string(),
            execution_enabled: config.allow_execution,
            supported_version_range: supported_range,
            candidates_checked: reports,
            discovery_diagnostics: diagnostics,
        }
    }

    /// Collects ordered interpreter candidates according to CEMP precedence rules.
    pub fn collect_candidates(
        config: &PythonRuntimeConfig,
    ) -> Vec<(PathBuf, PythonRuntimeProfile)> {
        let mut out = Vec::new();

        // 1. Explicit host/project configuration.
        if let Some(explicit) = &config.explicit_interpreter {
            out.push((explicit.clone(), PythonRuntimeProfile::ExplicitProject));
        }

        // 2. Managed virtual environments.
        for venv_dir in &config.managed_venv_dirs {
            #[cfg(windows)]
            {
                out.push((
                    venv_dir.join("Scripts").join("python.exe"),
                    PythonRuntimeProfile::ManagedVenv,
                ));
            }
            #[cfg(not(windows))]
            {
                out.push((
                    venv_dir.join("bin").join("python3"),
                    PythonRuntimeProfile::ManagedVenv,
                ));
                out.push((
                    venv_dir.join("bin").join("python"),
                    PythonRuntimeProfile::ManagedVenv,
                ));
            }
        }

        // 3. Configured system Python from PATH and platform standard install locations.
        if let Some(path_var) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path_var) {
                #[cfg(windows)]
                {
                    out.push((
                        dir.join("python3.exe"),
                        PythonRuntimeProfile::ConfiguredSystem,
                    ));
                    out.push((
                        dir.join("python.exe"),
                        PythonRuntimeProfile::ConfiguredSystem,
                    ));
                }
                #[cfg(not(windows))]
                {
                    out.push((
                        dir.join("python3.15"),
                        PythonRuntimeProfile::ConfiguredSystem,
                    ));
                    out.push((
                        dir.join("python3.14"),
                        PythonRuntimeProfile::ConfiguredSystem,
                    ));
                    out.push((
                        dir.join("python3.13"),
                        PythonRuntimeProfile::ConfiguredSystem,
                    ));
                    out.push((
                        dir.join("python3.12"),
                        PythonRuntimeProfile::ConfiguredSystem,
                    ));
                    out.push((dir.join("python3"), PythonRuntimeProfile::ConfiguredSystem));
                    out.push((dir.join("python"), PythonRuntimeProfile::ConfiguredSystem));
                }
            }
        }

        #[cfg(windows)]
        {
            // Standard per-user and per-machine Windows Python installers, including
            // PEP 773 Python Install Manager (`%LOCALAPPDATA%\Python\pythoncore-*`).
            if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
                let local_base = PathBuf::from(&local_app_data);
                collect_windows_python_subdirs(
                    &local_base.join("Programs").join("Python"),
                    &["Python3"],
                    &mut out,
                );
                collect_windows_python_subdirs(
                    &local_base.join("Python"),
                    &["pythoncore-"],
                    &mut out,
                );
                for conda in ["miniconda3", "anaconda3"] {
                    out.push((
                        local_base.join(conda).join("python.exe"),
                        PythonRuntimeProfile::ConfiguredSystem,
                    ));
                }
            }
            for root_dir in [r"C:\", r"C:\Program Files", r"C:\Program Files (x86)"] {
                collect_windows_python_subdirs(Path::new(root_dir), &["Python3"], &mut out);
            }
            if let Some(user_profile) = std::env::var_os("USERPROFILE") {
                let home = PathBuf::from(user_profile);
                out.push((
                    home.join("scoop")
                        .join("apps")
                        .join("python")
                        .join("current")
                        .join("python.exe"),
                    PythonRuntimeProfile::ConfiguredSystem,
                ));
                for conda in ["miniconda3", "anaconda3", "miniforge3", "mambaforge"] {
                    out.push((
                        home.join(conda).join("python.exe"),
                        PythonRuntimeProfile::ConfiguredSystem,
                    ));
                }
            }
            for conda in [
                r"C:\ProgramData\miniconda3\python.exe",
                r"C:\ProgramData\anaconda3\python.exe",
            ] {
                out.push((PathBuf::from(conda), PythonRuntimeProfile::ConfiguredSystem));
            }
        }

        #[cfg(target_os = "macos")]
        {
            for p in [
                "/opt/homebrew/bin/python3.15",
                "/opt/homebrew/bin/python3.14",
                "/opt/homebrew/bin/python3.13",
                "/opt/homebrew/bin/python3.12",
                "/opt/homebrew/bin/python3",
                "/usr/local/bin/python3.15",
                "/usr/local/bin/python3.14",
                "/usr/local/bin/python3.13",
                "/usr/local/bin/python3.12",
                "/usr/local/bin/python3",
                "/usr/bin/python3",
            ] {
                out.push((PathBuf::from(p), PythonRuntimeProfile::ConfiguredSystem));
            }
        }

        #[cfg(target_os = "linux")]
        {
            for p in [
                "/usr/local/bin/python3.15",
                "/usr/local/bin/python3.14",
                "/usr/local/bin/python3.13",
                "/usr/local/bin/python3.12",
                "/usr/local/bin/python3",
                "/usr/bin/python3.15",
                "/usr/bin/python3.14",
                "/usr/bin/python3.13",
                "/usr/bin/python3.12",
                "/usr/bin/python3",
            ] {
                out.push((PathBuf::from(p), PythonRuntimeProfile::ConfiguredSystem));
            }
        }

        // 4. Approved vendor-provided interpreters (only when explicitly permitted).
        if config.allow_vendor_runtime {
            for vendor_exe in &config.vendor_interpreters {
                out.push((vendor_exe.clone(), PythonRuntimeProfile::VendorProvided));
            }
        }

        out
    }

    async fn probe_candidate(
        canonical_exe: &Path,
        probe_script: &Path,
        profile: PythonRuntimeProfile,
        config: &PythonRuntimeConfig,
    ) -> Result<PythonInterpreter, PythonRuntimeError> {
        let mut cmd = Command::new(canonical_exe);
        cmd.arg("-I")
            .arg(probe_script)
            .env_clear()
            .envs(minimal_isolated_python_env())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        cemp_adapter_api::prepare_std_command(cmd.as_std_mut());

        let timeout = Duration::from_millis(config.limits.probe_timeout_ms);
        let output = tokio::time::timeout(timeout, cmd.output())
            .await
            .map_err(|_| {
                PythonRuntimeError::new(
                    codes::ERR_PYTHON_PROBE_FAILED,
                    format!(
                        "Python probe timed out after {}ms for '{}'",
                        config.limits.probe_timeout_ms,
                        canonical_exe.display()
                    ),
                    true,
                    None,
                )
            })?
            .map_err(|e| {
                PythonRuntimeError::new(
                    codes::ERR_PYTHON_PROBE_FAILED,
                    format!(
                        "Failed to execute probe on '{}': {}",
                        canonical_exe.display(),
                        e
                    ),
                    false,
                    None,
                )
            })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_PROBE_FAILED,
                format!(
                    "Probe exited with status {:?} for '{}': {}",
                    output.status.code(),
                    canonical_exe.display(),
                    stderr.trim()
                ),
                false,
                None,
            ));
        }

        if output.stdout.len() > 64 * 1024 {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_OUTPUT_TOO_LARGE,
                "Python probe stdout exceeded 64KiB bound",
                false,
                None,
            ));
        }

        let parsed: ProbeOutputPayload = serde_json::from_slice(&output.stdout).map_err(|e| {
            PythonRuntimeError::new(
                codes::ERR_PYTHON_PROBE_FAILED,
                format!(
                    "Probe returned invalid JSON for '{}': {}",
                    canonical_exe.display(),
                    e
                ),
                false,
                None,
            )
        })?;

        if parsed.schema_version != "cemp.python.probe.v1" {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_PROTOCOL_MISMATCH,
                format!(
                    "Unexpected probe schema '{}' from '{}'",
                    parsed.schema_version,
                    canonical_exe.display()
                ),
                false,
                None,
            ));
        }

        let mut version = PythonVersion::new(
            parsed.version_info.major,
            parsed.version_info.minor,
            parsed.version_info.micro,
        );
        version.releaselevel = parsed.version_info.releaselevel;

        if !version.satisfies_range(&config.min_version, &config.max_version_exclusive) {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_INTERPRETER_UNSUPPORTED_VERSION,
                format!(
                    "Python {} ({}) is outside supported range >={}, <{}",
                    version,
                    canonical_exe.display(),
                    config.min_version,
                    config.max_version_exclusive
                ),
                false,
                Some("Select a Python 3.12–3.15 interpreter."),
            ));
        }

        let sys_executable = PathBuf::from(&parsed.sys_executable);
        if !sys_executable.exists() {
            return Err(PythonRuntimeError::new(
                codes::ERR_PYTHON_PROBE_FAILED,
                format!(
                    "Reported sys.executable '{}' does not exist",
                    sys_executable.display()
                ),
                false,
                None,
            ));
        }

        let _ = parsed.version;

        Ok(PythonInterpreter {
            executable: canonical_exe.to_path_buf(),
            canonical_executable: canonical_exe.to_path_buf(),
            sys_executable,
            version,
            implementation: parsed.implementation,
            os: parsed.os,
            arch: parsed.arch,
            is_venv: parsed.is_venv,
            isolated_mode: parsed.isolated_mode,
            prefix: PathBuf::from(parsed.prefix),
            base_prefix: PathBuf::from(parsed.base_prefix),
            profile,
            packages: parsed.packages,
        })
    }
}

#[cfg(windows)]
fn collect_windows_python_subdirs(
    parent: &Path,
    prefixes: &[&str],
    out: &mut Vec<(PathBuf, PythonRuntimeProfile)>,
) {
    let Ok(entries) = std::fs::read_dir(parent) else {
        return;
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name();
            let name_str = name.to_str()?;
            let matches_prefix = prefixes.iter().any(|p| {
                name_str
                    .to_ascii_lowercase()
                    .starts_with(&p.to_ascii_lowercase())
            });
            if matches_prefix && e.file_type().ok().is_some_and(|ft| ft.is_dir()) {
                Some(e.path())
            } else {
                None
            }
        })
        .collect();
    // Sort descending so newer versions (e.g. Python315, Python314, Python313, Python312) come first.
    dirs.sort_by(|a, b| b.cmp(a));
    for dir in dirs {
        out.push((
            dir.join("python.exe"),
            PythonRuntimeProfile::ConfiguredSystem,
        ));
    }
}
