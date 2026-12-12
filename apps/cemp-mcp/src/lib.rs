pub mod catalog;
pub mod desktop_introspection;
pub mod http_transport;
pub mod stdio_tool_stats;
pub mod stdio_transport;
pub mod structured_output;
pub mod tools;
pub mod tools_cad_h3;
pub mod workers;
pub mod workflows;

use cemp_adapter_api::{McpProfile, ToolCatalogMetadata};
use rmcp::{
    handler::server::{
        router::tool::ToolRouter,
        tool::{Parameters, ToolCallContext},
    },
    model::{
        CallToolRequestParam, CallToolResult, Content, Implementation, ListToolsResult,
        PaginatedRequestParam, ServerCapabilities, ServerInfo,
    },
    service::RequestContext,
    tool, tool_router, ErrorData as McpError, RoleServer, ServerHandler,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolCallCount {
    pub tool_name: String,
    pub count: u64,
}

#[derive(Debug, Default)]
pub struct ToolCallStats {
    by_tool: RwLock<BTreeMap<String, u64>>,
}

impl ToolCallStats {
    pub fn record(&self, tool_name: &str) {
        let mut guard = self
            .by_tool
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let count = guard.entry(tool_name.to_owned()).or_default();
        *count = count.saturating_add(1);
    }

    pub fn snapshot(&self) -> (u64, Vec<ToolCallCount>) {
        let guard = self
            .by_tool
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let total = guard.values().copied().fold(0, u64::saturating_add);
        (total, sorted_tool_counts(&guard))
    }
}

fn sorted_tool_counts(by_tool: &BTreeMap<String, u64>) -> Vec<ToolCallCount> {
    let mut counts: Vec<_> = by_tool
        .iter()
        .map(|(tool_name, &count)| ToolCallCount {
            tool_name: tool_name.clone(),
            count,
        })
        .collect();
    counts.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.tool_name.cmp(&b.tool_name))
    });
    counts
}

#[derive(Clone)]
pub struct CempServer {
    pub workspace: PathBuf,
    pub tool_router: ToolRouter<Self>,
    pub python_runtime: Arc<cemp_python_runtime::PythonWorkerManager>,
    pub autocad_runtime: crate::workers::runtime::PersistentWorkerSlot,
    pub rfem_runtime: crate::workers::runtime::PersistentWorkerSlot,
    pub sap2000_runtime: crate::workers::runtime::PersistentWorkerSlot,
    pub active_profiles: Arc<RwLock<BTreeSet<McpProfile>>>,
    pub tool_catalog: Arc<Vec<ToolCatalogMetadata>>,
    pub sap2000_reset_permission: Arc<RwLock<cemp_adapter_api::PermissionContext>>,
    pub tool_call_stats: Arc<ToolCallStats>,
    stdio_tool_stats: Option<stdio_tool_stats::StdioToolStats>,
}

#[derive(Debug, Default, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sap2000ResetParams {}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectInitParams {
    /// Engineering project name (e.g., 'Portal Frame Warehouse')
    pub project_name: String,
    /// Preferred unit system: 'SI_MM_N' (default) or 'SI_M_KN'
    pub unit_preset: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ManifestVerifyParams {
    /// Relative path to manifest file (defaults to 'manifest.json')
    pub manifest_file: Option<String>,
}

#[tool_router(router = tool_router)]
impl CempServer {
    pub fn new(workspace: PathBuf) -> Self {
        let active_profiles = resolve_profiles_with_warning();
        Self::with_profiles(workspace, active_profiles)
    }

    pub fn with_profiles(workspace: PathBuf, profiles: BTreeSet<McpProfile>) -> Self {
        let py_cfg = workflows::python_runtime::resolve_default_python_config(&workspace);
        let python_runtime = Arc::new(
            cemp_python_runtime::PythonWorkerManager::with_default_registry(py_cfg)
                .expect("built-in Python worker registry is always valid"),
        );
        Self::with_python_runtime_and_profiles(workspace, python_runtime, profiles)
    }

    pub fn with_python_runtime(
        workspace: PathBuf,
        python_runtime: Arc<cemp_python_runtime::PythonWorkerManager>,
    ) -> Self {
        let active_profiles = resolve_profiles_with_warning();
        Self::with_python_runtime_and_profiles(workspace, python_runtime, active_profiles)
    }

    pub fn with_python_runtime_and_profiles(
        workspace: PathBuf,
        python_runtime: Arc<cemp_python_runtime::PythonWorkerManager>,
        profiles: BTreeSet<McpProfile>,
    ) -> Self {
        let tool_catalog = Arc::new(catalog::build_platform_tool_catalog());
        let sap2000_reset_permission =
            Arc::new(RwLock::new(resolve_default_sap2000_reset_permission()));
        Self {
            workspace,
            tool_router: Self::tool_router(),
            python_runtime,
            autocad_runtime: crate::workers::runtime::PersistentWorkerSlot::new(),
            rfem_runtime: crate::workers::runtime::PersistentWorkerSlot::new(),
            sap2000_runtime: crate::workers::runtime::PersistentWorkerSlot::new(),
            active_profiles: Arc::new(RwLock::new(profiles)),
            tool_catalog,
            sap2000_reset_permission,
            tool_call_stats: Arc::new(ToolCallStats::default()),
            stdio_tool_stats: None,
        }
    }

    pub fn with_stdio_tool_stats(mut self) -> Self {
        self.stdio_tool_stats = stdio_tool_stats::StdioToolStats::for_stdio();
        self
    }

    /// Updates the host permission context enforced by `cemp_sap2000_reset`.
    pub fn set_sap2000_reset_permission(&self, permission: cemp_adapter_api::PermissionContext) {
        *self
            .sap2000_reset_permission
            .write()
            .expect("sap2000_reset_permission lock poisoned") = permission;
    }

    /// Returns a snapshot of the permission context enforced by `cemp_sap2000_reset`.
    pub fn sap2000_reset_permission(&self) -> cemp_adapter_api::PermissionContext {
        self.sap2000_reset_permission
            .read()
            .expect("sap2000_reset_permission lock poisoned")
            .clone()
    }

    /// Returns the static catalog metadata for all registered CEMP MCP tools.
    pub fn catalog(&self) -> &[ToolCatalogMetadata] {
        &self.tool_catalog
    }

    /// Creates a new MCP session server handle with session-local active profiles
    /// while sharing persistent worker supervision slots across clients.
    pub fn fork_session(&self) -> Self {
        let initial_profiles = self.active_profiles();
        Self {
            workspace: self.workspace.clone(),
            tool_router: self.tool_router.clone(),
            python_runtime: self.python_runtime.clone(),
            autocad_runtime: self.autocad_runtime.clone(),
            rfem_runtime: self.rfem_runtime.clone(),
            sap2000_runtime: self.sap2000_runtime.clone(),
            active_profiles: Arc::new(RwLock::new(initial_profiles)),
            tool_catalog: self.tool_catalog.clone(),
            sap2000_reset_permission: self.sap2000_reset_permission.clone(),
            tool_call_stats: self.tool_call_stats.clone(),
            stdio_tool_stats: self.stdio_tool_stats.clone(),
        }
    }

    /// Returns a snapshot of currently active MCP session profiles.
    pub fn active_profiles(&self) -> BTreeSet<McpProfile> {
        self.active_profiles
            .read()
            .expect("active_profiles lock poisoned")
            .clone()
    }

    /// Replaces the active MCP session profiles. Returns `true` if the set changed.
    pub fn set_active_profiles(&self, profiles: BTreeSet<McpProfile>) -> bool {
        let mut guard = self
            .active_profiles
            .write()
            .expect("active_profiles lock poisoned");
        if *guard == profiles {
            return false;
        }
        *guard = profiles;
        true
    }

    /// Enables additional MCP profiles for the current session. Returns `true` if the set changed.
    pub fn enable_profiles<I: IntoIterator<Item = McpProfile>>(&self, profiles: I) -> bool {
        let mut guard = self
            .active_profiles
            .write()
            .expect("active_profiles lock poisoned");
        let mut changed = false;
        for profile in profiles {
            if guard.insert(profile) {
                changed = true;
            }
        }
        changed
    }

    /// Disables the specified MCP profiles for the current session. Returns `true` if the set changed.
    pub fn disable_profiles<I: IntoIterator<Item = McpProfile>>(&self, profiles: I) -> bool {
        let mut guard = self
            .active_profiles
            .write()
            .expect("active_profiles lock poisoned");
        let mut changed = false;
        for profile in profiles {
            if guard.remove(&profile) {
                changed = true;
            }
        }
        changed
    }

    /// Returns `true` when `tool_name` is active for `ListTools` and callable under current profiles.
    pub fn is_tool_active(&self, tool_name: &str) -> bool {
        let active = self.active_profiles();
        catalog::is_tool_active_for_profiles(tool_name, &active, &self.tool_catalog)
    }

    /// Returns only the MCP tool definitions active for the current session profiles.
    pub fn list_active_tools(&self) -> Vec<rmcp::model::Tool> {
        let active = self.active_profiles();
        self.tool_router
            .list_all()
            .into_iter()
            .filter(|tool| {
                catalog::is_tool_active_for_profiles(
                    tool.name.as_ref(),
                    &active,
                    &self.tool_catalog,
                )
            })
            .collect()
    }

    /// Gracefully shuts down persistent worker runtimes managed by this MCP server (`CORE-002`).
    pub async fn shutdown_workers(&self, reason: &str) {
        let _ = self.autocad_runtime.shutdown(reason).await;
        let _ = self.rfem_runtime.shutdown(reason).await;
        let _ = self.sap2000_runtime.shutdown(reason).await;
    }

    #[tool(
        name = "cemp_system_info",
        description = "Inspect host environment, toolchain, installed engineering software (AutoCAD, SAP2000), and CEMP capabilities."
    )]
    pub async fn cemp_system_info(&self) -> Result<CallToolResult, McpError> {
        let report = tools::handle_system_info(&self.workspace);
        let text = serde_json::to_string_pretty(&report).unwrap_or_default();
        Ok(CallToolResult::success(vec![Content::text(text)]))
    }

    #[tool(
        name = "cemp_project_init",
        description = "Initialize a new civil/structural project definition with deterministic canonical ID, revision 1, and initial manifest."
    )]
    pub async fn cemp_project_init(
        &self,
        params: Parameters<ProjectInitParams>,
    ) -> Result<CallToolResult, McpError> {
        let p = params.0;
        match tools::handle_project_init(&self.workspace, &p.project_name, p.unit_preset.as_deref())
        {
            Ok(res) => {
                let text = serde_json::to_string_pretty(&res).unwrap_or_default();
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(err) => Ok(CallToolResult::error(vec![Content::text(format!(
                "Project init failed: {err}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_manifest_verify",
        description = "Verify SHA-256 integrity and stale status of all generated project artifacts (DXF, XLSX, SDB) against manifest."
    )]
    pub async fn cemp_manifest_verify(
        &self,
        params: Parameters<ManifestVerifyParams>,
    ) -> Result<CallToolResult, McpError> {
        let p = params.0;
        match tools::handle_manifest_verify(&self.workspace, p.manifest_file.as_deref()) {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).unwrap_or_default();
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(err) => Ok(CallToolResult::error(vec![Content::text(format!(
                "Manifest verification failed: {err}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_dxf_inspect",
        description = "Inspect a workspace-contained DXF, report supported entity counts/layers, and return explicit unsupported-entity diagnostics."
    )]
    pub async fn cemp_dxf_inspect(
        &self,
        params: Parameters<tools::DxfInspectParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_dxf_inspect(&self.workspace, &params.0) {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).map_err(|error| {
                    McpError::internal_error(
                        format!("DXF inspection serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "DXF inspection failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_dxf_workflow",
        description = "Import, validate, export, and reopen-verify supported geometry in workspace-contained DXF files."
    )]
    pub async fn cemp_dxf_workflow(
        &self,
        params: Parameters<tools::DxfWorkflowParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_dxf_workflow(&self.workspace, &params.0) {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).map_err(|error| {
                    McpError::internal_error(
                        format!("DXF workflow serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "DXF workflow failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_excel_inspect",
        description = "Inspect a workspace-contained XLSX workbook with bounded typed non-empty cells. Formula recalculation is not supported."
    )]
    pub async fn cemp_excel_inspect(
        &self,
        params: Parameters<tools::ExcelInspectParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_excel_inspect(&self.workspace, &params.0) {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).map_err(|error| {
                    McpError::internal_error(
                        format!("Excel inspection serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "Excel inspection failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_excel_read_table",
        description = "Read a CEMP EngineeringTable from a workspace-contained XLSX while preserving typed cells, units, source coordinates, and provenance."
    )]
    pub async fn cemp_excel_read_table(
        &self,
        params: Parameters<tools::ExcelReadTableParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_excel_read_table(&self.workspace, &params.0) {
            Ok(table) => {
                let text = serde_json::to_string_pretty(&table).map_err(|error| {
                    McpError::internal_error(
                        format!("Excel table serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "Excel table read failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_excel_table_preview",
        description = "Validate an XLSX EngineeringTable create/update and return a deterministic preview token. This tool never changes files."
    )]
    pub async fn cemp_excel_table_preview(
        &self,
        params: Parameters<tools::ExcelTablePreviewParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_excel_table_preview(&self.workspace, &params.0) {
            Ok(preview) => {
                let text = serde_json::to_string_pretty(&preview).map_err(|error| {
                    McpError::internal_error(
                        format!("Excel preview serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "Excel table preview failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_excel_table_apply",
        description = "Apply only a valid cemp_excel_table_preview after explicit user approval; checks token, project revision, file hash, atomic replacement, manifest registration, and readback."
    )]
    pub async fn cemp_excel_table_apply(
        &self,
        params: Parameters<tools::ExcelTableApplyParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_excel_table_apply(&self.workspace, &params.0) {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).map_err(|error| {
                    McpError::internal_error(
                        format!("Excel apply serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "Excel table apply failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_excel_inspect_formulas",
        description = "Inspect an existing styled/multi-sheet XLSX workbook via Rust NonDestructivePatch + openpyxl: returns formulas, cached values, merged ranges, styles, and embedded drawing/media/chart inventory without modifying the file."
    )]
    pub async fn cemp_excel_inspect_formulas(
        &self,
        params: Parameters<workflows::ExcelInspectFormulasParams>,
    ) -> Result<CallToolResult, McpError> {
        workflows::handle_excel_inspect_formulas(&self.workspace, &self.python_runtime, &params.0)
            .await
    }

    #[tool(
        name = "cemp_excel_patch_preview",
        description = "Validate non-destructive cell/table patches against a styled multi-sheet XLSX (preserving drawings, charts, styles, and formulas), enforce formula-overwrite guards, and issue an HMAC preview token."
    )]
    pub async fn cemp_excel_patch_preview(
        &self,
        params: Parameters<workflows::ExcelPatchPreviewParams>,
    ) -> Result<CallToolResult, McpError> {
        workflows::handle_excel_patch_preview(&self.workspace, &self.python_runtime, &params.0)
            .await
    }

    #[tool(
        name = "cemp_excel_patch_apply",
        description = "Apply only a valid cemp_excel_patch_preview after explicit user approval (approved=true); uses sandboxed openpyxl worker with readback verification and manifest registration."
    )]
    pub async fn cemp_excel_patch_apply(
        &self,
        params: Parameters<workflows::ExcelPatchApplyParams>,
    ) -> Result<CallToolResult, McpError> {
        workflows::handle_excel_patch_apply(&self.workspace, &self.python_runtime, &params.0).await
    }

    #[tool(
        name = "cemp_excel_com_recalculate_export",
        description = "Run Excel COM CalculateFullRebuild with macros disabled. Supply input_file, approved=true and output_xlsx_file or output_pdf_file. Existing targets require overwrite_authorized=true. Do not send approval_reference."
    )]
    pub async fn cemp_excel_com_recalculate_export(
        &self,
        params: Parameters<workflows::ExcelComRecalculateParams>,
    ) -> Result<CallToolResult, McpError> {
        workflows::handle_excel_com_recalculate_export(
            &self.workspace,
            &self.python_runtime,
            &params.0,
        )
        .await
    }

    #[tool(
        name = "cemp_excel_workbook_preview",
        description = "Preview workbook authoring operations (create/copy sheet, Excel tables, named ranges, bounded formats/print setup, local charts) with protection/macro/.xlsb checks and HMAC preview_token."
    )]
    pub async fn cemp_excel_workbook_preview(
        &self,
        params: Parameters<workflows::ExcelWorkbookPreviewParams>,
    ) -> Result<CallToolResult, McpError> {
        workflows::handle_excel_workbook_preview(&self.workspace, &self.python_runtime, &params.0)
            .await
    }

    #[tool(
        name = "cemp_excel_workbook_apply",
        description = "Apply approved Excel workbook authoring operations (sheets, tables, named ranges, formats, print setup, charts) via sandboxed openpyxl worker with readback verification and manifest registration."
    )]
    pub async fn cemp_excel_workbook_apply(
        &self,
        params: Parameters<workflows::ExcelWorkbookApplyParams>,
    ) -> Result<CallToolResult, McpError> {
        workflows::handle_excel_workbook_apply(&self.workspace, &self.python_runtime, &params.0)
            .await
    }

    #[tool(
        name = "cemp_dxf_quantity_preview",
        description = "Read-only end-to-end DXF-to-quantity takeoff preview: ingests DXF geometry, filters selected layers, runs deterministic measurement and layer takeoff recipes, reconciles independent totals, previews XLSX update, and returns a bound SHA-256 preview token without modifying files."
    )]
    pub async fn cemp_dxf_quantity_preview(
        &self,
        params: Parameters<tools::DxfQuantityPreviewParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_dxf_quantity_preview(&self.workspace, &params.0) {
            Ok(preview) => {
                let text = serde_json::to_string_pretty(&preview).map_err(|error| {
                    McpError::internal_error(
                        format!("DXF quantity preview serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "DXF quantity preview failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_dxf_quantity_apply",
        description = "Transactional DXF-to-quantity XLSX apply: requires explicit approved=true (and allow_partial_results=true for partial takeoffs), revalidates source DXF SHA-256, project revision, recipes, reconciliation, and preview token, writes and semantically verifies the XLSX report, and registers ArtifactType::ScheduleXlsx in manifest.json."
    )]
    pub async fn cemp_dxf_quantity_apply(
        &self,
        params: Parameters<tools::DxfQuantityApplyParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_dxf_quantity_apply(&self.workspace, &params.0) {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).map_err(|error| {
                    McpError::internal_error(
                        format!("DXF quantity apply serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "DXF quantity apply failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_autocad_status",
        description = "Query the status of AutoCAD integration: worker runtime health, discovered running AutoCAD instances with CEMP plugin, and open drawing documents."
    )]
    pub async fn cemp_autocad_status(
        &self,
        params: Parameters<tools::AutocadStatusParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_autocad_status_with_slot(
            &self.workspace,
            &self.autocad_runtime,
            &params.0,
        )
        .await
        {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).map_err(|error| {
                    McpError::internal_error(
                        format!("AutoCAD status serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "AutoCAD status failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_autocad_drawing_inspect",
        description = "Perform typed, bounded, read-only inspection of the active or selected AutoCAD drawing: layer table, LINE/CIRCLE/ARC/LWPOLYLINE geometry in canonical SI meters, and diagnostics for unsupported entities."
    )]
    pub async fn cemp_autocad_drawing_inspect(
        &self,
        params: Parameters<tools::AutocadDrawingInspectParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_autocad_drawing_inspect_with_slot(
            &self.workspace,
            &self.autocad_runtime,
            &params.0,
        )
        .await
        {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).map_err(|error| {
                    McpError::internal_error(
                        format!("AutoCAD drawing inspection serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "AutoCAD drawing inspection failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_autocad_drawing_preview_change",
        description = "Preview and cryptographically bind safe, closed drawing mutation operations (create layer, line, circle, arc, polyline, layer reassignments) on the active AutoCAD drawing."
    )]
    pub async fn cemp_autocad_drawing_preview_change(
        &self,
        params: Parameters<tools::AutocadDrawingPreviewParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_autocad_drawing_preview_change_with_slot(
            &self.workspace,
            &self.autocad_runtime,
            &params.0,
        )
        .await
        {
            Ok(resp) => {
                let text = serde_json::to_string_pretty(&resp).map_err(|error| {
                    McpError::internal_error(
                        format!("AutoCAD drawing preview serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "AutoCAD drawing preview failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_autocad_drawing_apply_change",
        description = "Apply approved, verified drawing mutation operations to the active AutoCAD drawing inside a single transaction with in-process readback."
    )]
    pub async fn cemp_autocad_drawing_apply_change(
        &self,
        params: Parameters<tools::AutocadDrawingApplyParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_autocad_drawing_apply_change_with_slot(
            &self.workspace,
            &self.autocad_runtime,
            &params.0,
        )
        .await
        {
            Ok(resp) => {
                let text = serde_json::to_string_pretty(&resp).map_err(|error| {
                    McpError::internal_error(
                        format!("AutoCAD drawing apply serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "AutoCAD drawing apply failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_autocad_drawing_export_dxf_copy",
        description = "Export a DXF copy of the active AutoCAD drawing into a staging directory for host-side cryptographic and structural verification."
    )]
    pub async fn cemp_autocad_drawing_export_dxf_copy(
        &self,
        params: Parameters<tools::AutocadExportDxfCopyParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_autocad_drawing_export_dxf_copy_with_slot(
            &self.workspace,
            &self.autocad_runtime,
            &params.0,
        )
        .await
        {
            Ok(resp) => {
                let text = serde_json::to_string_pretty(&resp).map_err(|error| {
                    McpError::internal_error(
                        format!("AutoCAD export DXF copy serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "AutoCAD export DXF copy failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_dxf_query_entities",
        description = "Paginated, filtered read-only query of workspace-contained DXF entities (layer, type, handle, 3D bbox, property filters) with stale-revision detection."
    )]
    pub async fn cemp_dxf_query_entities(
        &self,
        params: Parameters<tools::DxfQueryEntitiesParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_dxf_query_entities(&self.workspace, &params.0) {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).map_err(|error| {
                    McpError::internal_error(
                        format!("DXF query serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "DXF query failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_dxf_blocks_and_text_inspect",
        description = "Inspect DXF layer visual properties (frozen/locked/off), block definitions, cyclic nesting diagnostics, and annotation/hatch counts."
    )]
    pub async fn cemp_dxf_blocks_and_text_inspect(
        &self,
        params: Parameters<tools::DxfBlocksAndTextParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_dxf_blocks_and_text_inspect(&self.workspace, &params.0) {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).map_err(|error| {
                    McpError::internal_error(
                        format!("DXF blocks/text inspect serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "DXF blocks/text inspection failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_dxf_batch_preview",
        description = "Validate a headless DXF batch mutation plan (move/copy/rotate/scale/mirror/offset/erase/set_properties/blocks/text/dimensions), compute diff/chunk count, and issue a single-use HMAC-SHA256 preview token."
    )]
    pub async fn cemp_dxf_batch_preview(
        &self,
        params: Parameters<tools::DxfBatchPreviewParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_dxf_batch_preview(&self.workspace, &params.0) {
            Ok(preview) => {
                let text = serde_json::to_string_pretty(&preview).map_err(|error| {
                    McpError::internal_error(
                        format!("DXF batch preview serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "DXF batch preview failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_dxf_batch_apply",
        description = "Apply an approved headless DXF batch mutation plan in verified chunks with single-use nonce consumption, atomic replacement, and post-commit readback verification."
    )]
    pub async fn cemp_dxf_batch_apply(
        &self,
        params: Parameters<tools::DxfBatchApplyParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_dxf_batch_apply(&self.workspace, &params.0) {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).map_err(|error| {
                    McpError::internal_error(
                        format!("DXF batch apply serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "DXF batch apply failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_autocad_query_entities",
        description = "Query live AutoCAD 2027 drawing entities with pagination, bbox, layer, type, handle filters, and large-payload v1.1 artifact transport."
    )]
    pub async fn cemp_autocad_query_entities(
        &self,
        params: Parameters<workflows::AutocadQueryEntitiesParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_autocad_query_entities_with_slot(
            &self.workspace,
            &self.autocad_runtime,
            &params.0,
        )
        .await
        {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).map_err(|error| {
                    McpError::internal_error(
                        format!("AutoCAD query serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "AutoCAD query failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_autocad_annotations_and_blocks_inspect",
        description = "Inspect live AutoCAD 2027 layers, block definitions, cyclic nesting, annotations, PaperSpace layouts, and external references."
    )]
    pub async fn cemp_autocad_annotations_and_blocks_inspect(
        &self,
        params: Parameters<workflows::AutocadAnnotationsAndBlocksParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_autocad_annotations_and_blocks_with_slot(
            &self.workspace,
            &self.autocad_runtime,
            &params.0,
        )
        .await
        {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).map_err(|error| {
                    McpError::internal_error(
                        format!("AutoCAD annotations/blocks inspect failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "AutoCAD annotations/blocks inspect failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_autocad_edit_preview",
        description = "Preview chunked AutoCAD 2027 drafting operations across 34 H3 + CAD-X1 op types (2D primitives, blocks, text/dimensions, transforms, trim/extend/fillet/chamfer/join/break/explode/pedit/array/overkill, layers, region2d) and issue single-use HMAC preview token."
    )]
    pub async fn cemp_autocad_edit_preview(
        &self,
        params: Parameters<workflows::AutocadEditPreviewParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_autocad_edit_preview_with_slot(
            &self.workspace,
            &self.autocad_runtime,
            &params.0,
        )
        .await
        {
            Ok(resp) => {
                let text = serde_json::to_string_pretty(&resp).map_err(|error| {
                    McpError::internal_error(
                        format!("AutoCAD edit preview serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "AutoCAD edit preview failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_autocad_edit_apply",
        description = "Apply approved AutoCAD 2027 H3 + CAD-X1 drafting operations (34 op types) in transactional chunks with single-use token verification and readback."
    )]
    pub async fn cemp_autocad_edit_apply(
        &self,
        params: Parameters<workflows::AutocadEditApplyParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_autocad_edit_apply_with_slot(
            &self.workspace,
            &self.autocad_runtime,
            &params.0,
        )
        .await
        {
            Ok(resp) => {
                let text = serde_json::to_string_pretty(&resp).map_err(|error| {
                    McpError::internal_error(
                        format!("AutoCAD edit apply serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "AutoCAD edit apply failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_autocad_document_preview",
        description = "Preview controlled AutoCAD 2027 document lifecycle actions (open, save, save_as, configure_layout, plot_pdf, purge, audit, inspect_xrefs)."
    )]
    pub async fn cemp_autocad_document_preview(
        &self,
        params: Parameters<workflows::AutocadDocumentLifecycleParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_autocad_document_preview_with_slot(
            &self.workspace,
            &self.autocad_runtime,
            &params.0,
        )
        .await
        {
            Ok(resp) => {
                let text = serde_json::to_string_pretty(&resp).map_err(|error| {
                    McpError::internal_error(
                        format!("AutoCAD document preview serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "AutoCAD document preview failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_autocad_document_apply",
        description = "Apply approved AutoCAD 2027 document lifecycle actions with verified backups, PDF header/hash checks, and manifest registration."
    )]
    pub async fn cemp_autocad_document_apply(
        &self,
        params: Parameters<workflows::AutocadDocumentApplyParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_autocad_document_apply_with_slot(
            &self.workspace,
            &self.autocad_runtime,
            &params.0,
        )
        .await
        {
            Ok(resp) => {
                let text = serde_json::to_string_pretty(&resp).map_err(|error| {
                    McpError::internal_error(
                        format!("AutoCAD document apply serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "AutoCAD document apply failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_autocad_measure_and_analyze",
        description = "Read-only 2D intersection (true/extended/tangent), OSNAP extraction, Block BOM schedule extraction, and CAD/grid table extraction into EngineeringTable in live AutoCAD 2027 or workspace DXF fallback."
    )]
    pub async fn cemp_autocad_measure_and_analyze(
        &self,
        params: Parameters<workflows::AutocadMeasureAndAnalyzeParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_autocad_measure_and_analyze_with_slot(
            &self.workspace,
            &self.autocad_runtime,
            &params.0,
        )
        .await
        {
            Ok(resp) => {
                let text = serde_json::to_string_pretty(&resp).map_err(|error| {
                    McpError::internal_error(
                        format!("AutoCAD measure and analyze serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "AutoCAD measure and analyze failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_autocad_select_and_filter",
        description = "Read-only spatial selection (window, crossing_window, window_polygon, crossing_polygon/fence), ByLayer visual property filtering, annotation filtering, and deep text search across live AutoCAD 2027 or workspace DXF fallback."
    )]
    pub async fn cemp_autocad_select_and_filter(
        &self,
        params: Parameters<workflows::AutocadSelectAndFilterParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_autocad_select_and_filter_with_slot(
            &self.workspace,
            &self.autocad_runtime,
            &params.0,
        )
        .await
        {
            Ok(resp) => {
                let text = serde_json::to_string_pretty(&resp).map_err(|error| {
                    McpError::internal_error(
                        format!("AutoCAD select and filter serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "AutoCAD select and filter failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_autocad_qa_and_compare",
        description = "Read-only 2D topology QA audit, layer usage/orphan audit, and closed boundary/island watertightness validation in live AutoCAD 2027 or workspace DXF fallback."
    )]
    pub async fn cemp_autocad_qa_and_compare(
        &self,
        params: Parameters<workflows::AutocadQaAndCompareParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_autocad_qa_and_compare_with_slot(
            &self.workspace,
            &self.autocad_runtime,
            &params.0,
        )
        .await
        {
            Ok(resp) => {
                let text = serde_json::to_string_pretty(&resp).map_err(|error| {
                    McpError::internal_error(
                        format!("AutoCAD QA and compare serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "AutoCAD QA and compare failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_autocad_layer_style_preview",
        description = "Preview AutoCAD 2027 layer governance (rename, merge, clone/set_current/delete_empty, layer states), linetype loading, text styles, and dimstyle/mleaderstyle/tablestyle updates."
    )]
    pub async fn cemp_autocad_layer_style_preview(
        &self,
        params: Parameters<workflows::AutocadLayerStylePreviewParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_autocad_layer_style_preview_with_slot(
            &self.workspace,
            &self.autocad_runtime,
            &params.0,
        )
        .await
        {
            Ok(resp) => {
                let text = serde_json::to_string_pretty(&resp).map_err(|error| {
                    McpError::internal_error(
                        format!("AutoCAD layer/style preview serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "AutoCAD layer/style preview failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_autocad_layer_style_apply",
        description = "Apply approved AutoCAD 2027 layer and style governance operations inside a verified transaction with full readback."
    )]
    pub async fn cemp_autocad_layer_style_apply(
        &self,
        params: Parameters<workflows::AutocadLayerStyleApplyParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_autocad_layer_style_apply_with_slot(
            &self.workspace,
            &self.autocad_runtime,
            &params.0,
        )
        .await
        {
            Ok(resp) => {
                let text = serde_json::to_string_pretty(&resp).map_err(|error| {
                    McpError::internal_error(
                        format!("AutoCAD layer/style apply serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "AutoCAD layer/style apply failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_autocad_block_xref_preview",
        description = "Preview AutoCAD 2027 block definition creation, rename/replace, attribute edit/ATTSYNC, WBLOCK export, and external XREF attach/overlay/detach/reload/unload/repath/bind operations."
    )]
    pub async fn cemp_autocad_block_xref_preview(
        &self,
        params: Parameters<workflows::AutocadBlockXrefPreviewParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_autocad_block_xref_preview_with_slot(
            &self.workspace,
            &self.autocad_runtime,
            &params.0,
        )
        .await
        {
            Ok(resp) => {
                let text = serde_json::to_string_pretty(&resp).map_err(|error| {
                    McpError::internal_error(
                        format!("AutoCAD block/xref preview serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "AutoCAD block/xref preview failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_autocad_block_xref_apply",
        description = "Apply approved AutoCAD 2027 block, attribute, WBLOCK export, and external XREF operations with readback verification and manifest registration."
    )]
    pub async fn cemp_autocad_block_xref_apply(
        &self,
        params: Parameters<workflows::AutocadBlockXrefApplyParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_autocad_block_xref_apply_with_slot(
            &self.workspace,
            &self.autocad_runtime,
            &params.0,
        )
        .await
        {
            Ok(resp) => {
                let text = serde_json::to_string_pretty(&resp).map_err(|error| {
                    McpError::internal_error(
                        format!("AutoCAD block/xref apply serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "AutoCAD block/xref apply failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_autocad_layout_viewport_preview",
        description = "Preview AutoCAD 2027 PaperSpace layout lifecycle, tab order & page setup, viewport creation/inspect/scale/lock, CHSPACE space transfer, and multi-layout PDF batch plotting."
    )]
    pub async fn cemp_autocad_layout_viewport_preview(
        &self,
        params: Parameters<workflows::AutocadLayoutViewportPreviewParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_autocad_layout_viewport_preview_with_slot(
            &self.workspace,
            &self.autocad_runtime,
            &params.0,
        )
        .await
        {
            Ok(resp) => {
                let text = serde_json::to_string_pretty(&resp).map_err(|error| {
                    McpError::internal_error(
                        format!("AutoCAD layout/viewport preview serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "AutoCAD layout/viewport preview failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_autocad_layout_viewport_apply",
        description = "Apply approved AutoCAD 2027 PaperSpace layout, page setup, viewport, CHSPACE, and multi-layout PDF batch plotting operations with readback, /MediaBox verification, and manifest registration."
    )]
    pub async fn cemp_autocad_layout_viewport_apply(
        &self,
        params: Parameters<workflows::AutocadLayoutViewportApplyParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_autocad_layout_viewport_apply_with_slot(
            &self.workspace,
            &self.autocad_runtime,
            &params.0,
        )
        .await
        {
            Ok(resp) => {
                let text = serde_json::to_string_pretty(&resp).map_err(|error| {
                    McpError::internal_error(
                        format!("AutoCAD layout/viewport apply serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "AutoCAD layout/viewport apply failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_autocad_civil2d_preview",
        description = "Preview CAD-X7 Civil/Structural 2D drafting workflows (#85 structural_grid_generate, #86 structural_plan_elements_draft, #87 foundation_and_footing_plan_draft, #88 section_elevation_and_detail_callouts, #89 rebar_annotation_and_bar_schedule, #90 structural_sheet_compose) with analytical verification and signed approval token."
    )]
    pub async fn cemp_autocad_civil2d_preview(
        &self,
        params: Parameters<workflows::AutocadCivil2dWorkflowPreviewParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_autocad_civil2d_preview_with_slot(
            &self.workspace,
            &self.autocad_runtime,
            &params.0,
        )
        .await
        {
            Ok(resp) => {
                let text = serde_json::to_string_pretty(&resp).map_err(|error| {
                    McpError::internal_error(
                        format!("AutoCAD Civil2D preview serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "AutoCAD Civil2D preview failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_autocad_civil2d_apply",
        description = "Apply approved CAD-X7 Civil/Structural 2D drafting workflows (#85-#90) in live AutoCAD 2027 or workspace DXF with transactional readback verification and role-grouped handles (2D drafting only; WorkflowVerified)."
    )]
    pub async fn cemp_autocad_civil2d_apply(
        &self,
        params: Parameters<workflows::AutocadCivil2dWorkflowApplyParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_autocad_civil2d_apply_with_slot(
            &self.workspace,
            &self.autocad_runtime,
            &params.0,
        )
        .await
        {
            Ok(resp) => {
                let text = serde_json::to_string_pretty(&resp).map_err(|error| {
                    McpError::internal_error(
                        format!("AutoCAD Civil2D apply serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "AutoCAD Civil2D apply failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_autocad_drawing_set_preview",
        description = "Preflight a bounded multi-DWG/DXF drawing set (1..=25 files) for containment, SHA-256 digests, DWG headers, and AutoCAD CoreConsole batch plot readiness, issuing an HMAC preview_token."
    )]
    pub async fn cemp_autocad_drawing_set_preview(
        &self,
        params: Parameters<workflows::AutocadDrawingSetPreviewParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_autocad_drawing_set_preview_with_slot(
            &self.workspace,
            &self.autocad_runtime,
            &params.0,
        )
        .await
        {
            Ok(resp) => {
                let text = serde_json::to_string_pretty(&resp).map_err(|error| {
                    McpError::internal_error(
                        format!("AutoCAD drawing set preview serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "AutoCAD drawing set preview failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_autocad_drawing_set_apply",
        description = "Execute an approved bounded multi-DWG batch PDF plot workflow with TOCTOU SHA-256 verification, PDF verification, and optional manifest registration."
    )]
    pub async fn cemp_autocad_drawing_set_apply(
        &self,
        params: Parameters<workflows::AutocadDrawingSetApplyParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_autocad_drawing_set_apply_with_slot(
            &self.workspace,
            &self.autocad_runtime,
            &params.0,
        )
        .await
        {
            Ok(resp) => {
                let text = serde_json::to_string_pretty(&resp).map_err(|error| {
                    McpError::internal_error(
                        format!("AutoCAD drawing set apply serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "AutoCAD drawing set apply failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_rfem_health",
        description = "Inspect local Dlubal RFEM 6 installation, RFEM6.exe process running state, gRPC port 9000 reachability, and API key configuration (strictly non-mutating)."
    )]
    pub async fn cemp_rfem_health(
        &self,
        params: Parameters<tools::RfemHealthParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_rfem_health_with_slot(&self.workspace, &self.rfem_runtime, &params.0)
            .await
        {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).map_err(|error| {
                    McpError::internal_error(
                        format!("RFEM health serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "RFEM health query failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_rfem_application_info",
        description = "Query RFEM 6 application metadata via official Dlubal Service method get_application_info() (tracked in API session, 0 Core request quota cost)."
    )]
    pub async fn cemp_rfem_application_info(
        &self,
        params: Parameters<tools::RfemApplicationInfoParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_rfem_application_info_with_slot(
            &self.workspace,
            &self.rfem_runtime,
            &params.0,
        )
        .await
        {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).map_err(|error| {
                    McpError::internal_error(
                        format!("RFEM application info serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "RFEM get_application_info failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_rfem_inspect_model",
        description = "Inspect the active RFEM 6 finite-element model and return normalized, dimension-safe CEMP structural domain representation (nodes, lines, members, materials, cross-sections, supports, and loading)."
    )]
    pub async fn cemp_rfem_inspect_model(
        &self,
        params: Parameters<tools::RfemInspectModelParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_rfem_model_inspect_with_slot(
            &self.workspace,
            &self.rfem_runtime,
            &params.0,
        )
        .await
        {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).map_err(|error| {
                    McpError::internal_error(
                        format!("RFEM model inspection serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "RFEM model inspection failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_rfem_model_preview",
        description = "Generate a deterministic RFEM 6 structural model (1D/2D/dynamic) creation plan, validate referential integrity and SI units, estimate API quota, and issue a plan-bound approval token."
    )]
    pub async fn cemp_rfem_model_preview(
        &self,
        params: Parameters<tools::RfemModelPreviewParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_rfem_model_preview(&self.workspace, &params.0).await {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).map_err(|error| {
                    McpError::internal_error(
                        format!("Model preview serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "Model preview failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_rfem_model_apply",
        description = "Apply an approved RFEM 6 structural model (1D/2D/dynamic) creation plan (requires explicit approved=true and valid approval token), with strict batching, H2 file-ref offload for multi-MB models, and closed-loop readback verification."
    )]
    pub async fn cemp_rfem_model_apply(
        &self,
        params: Parameters<tools::RfemModelApplyParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_rfem_model_apply_with_slot(
            &self.workspace,
            &self.rfem_runtime,
            &params.0,
        )
        .await
        {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).map_err(|error| {
                    McpError::internal_error(
                        format!("Model apply serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "Model apply failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_rfem_analysis_preview",
        description = "Generate a deterministic non-mutating preview and plan-bound HMAC approval token before running RFEM 6 linear static analysis."
    )]
    pub async fn cemp_rfem_analysis_preview(
        &self,
        params: Parameters<tools::RfemAnalysisPreviewParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_rfem_analysis_preview(&self.workspace, &params.0) {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).map_err(|error| {
                    McpError::internal_error(
                        format!("Analysis preview serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "RFEM analysis preview failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_rfem_analysis_run",
        description = "Execute RFEM 6 linear static analysis with strict model identity, plan-bound HMAC approval token, CoreRequestMeter accounting, and solver lifecycle tracking."
    )]
    pub async fn cemp_rfem_analysis_run(
        &self,
        params: Parameters<tools::RfemAnalysisRunParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_rfem_analysis_run_with_slot(
            &self.workspace,
            &self.rfem_runtime,
            &params.0,
        )
        .await
        {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).map_err(|error| {
                    McpError::internal_error(
                        format!("Analysis report serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "RFEM analysis execution failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_rfem_analysis_reconcile",
        description = "Read-only RFEM solver state reconciliation checking model reachability and has_results() without retrying calculation."
    )]
    pub async fn cemp_rfem_analysis_reconcile(
        &self,
        params: Parameters<tools::RfemAnalysisReconcileParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_rfem_analysis_reconcile_with_slot(
            &self.workspace,
            &self.rfem_runtime,
            &params.0,
        )
        .await
        {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).map_err(|error| {
                    McpError::internal_error(
                        format!("Analysis reconciliation serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "RFEM analysis reconciliation failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_rfem_results_preview",
        description = "Generate a read-only RFEM results extraction preview with canonical plan SHA-256 hash and approval token (0 Core quota)."
    )]
    pub async fn cemp_rfem_results_preview(
        &self,
        params: Parameters<tools::RfemResultsPreviewParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_rfem_results_preview(&self.workspace, &params.0).await {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).map_err(|error| {
                    McpError::internal_error(
                        format!("Results preview serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "RFEM results preview failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_rfem_results_extract",
        description = "Extract RFEM nodal displacements, support reactions, and member internal forces using a single-use approval token, persisting an SI-normalized EngineeringTable bundle verified on disk via SHA-256."
    )]
    pub async fn cemp_rfem_results_extract(
        &self,
        params: Parameters<tools::RfemResultsExtractParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_rfem_results_extract_with_slot(
            &self.workspace,
            &self.rfem_runtime,
            &params.0,
        )
        .await
        {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).map_err(|error| {
                    McpError::internal_error(
                        format!("Results extraction serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "RFEM results extraction failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_rfem_dynamic_results_extract",
        description = "Extract normalized RFEM 6 Modal (frequencies, mode shapes, effective modal masses) and Time-History dynamic results into a verified SI StructuralDynamicResultBundle artifact (requires explicit approval token from cemp_rfem_results_preview)."
    )]
    pub async fn cemp_rfem_dynamic_results_extract(
        &self,
        params: Parameters<tools::RfemDynamicResultsExtractParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_rfem_dynamic_results_extract_with_slot(
            &self.workspace,
            &self.rfem_runtime,
            &params.0,
        )
        .await
        {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).map_err(|error| {
                    McpError::internal_error(
                        format!("Dynamic results extraction serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "RFEM dynamic results extraction failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_rfem_export_preview",
        description = "Preview and authorize a native RFEM 6 model/report export (ifc, gltf, glb, csv, xlsx, printout_pdf/html/rtf; fails closed on unsupported dxf) with HMAC approval token."
    )]
    pub async fn cemp_rfem_export_preview(
        &self,
        params: Parameters<tools::RfemExportPreviewParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_rfem_export_preview(&self.workspace, &params.0).await {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).map_err(|error| {
                    McpError::internal_error(
                        format!("Export preview serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "RFEM export preview failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_rfem_export_apply",
        description = "Execute an approved RFEM 6 native export (ifc, gltf, glb, csv, xlsx, printout_pdf/html/rtf), verify written bytes SHA-256 on disk, and register in manifest.json."
    )]
    pub async fn cemp_rfem_export_apply(
        &self,
        params: Parameters<tools::RfemExportApplyParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_rfem_export_apply_with_slot(
            &self.workspace,
            &self.rfem_runtime,
            &params.0,
        )
        .await
        {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).map_err(|error| {
                    McpError::internal_error(
                        format!("Export apply serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "RFEM export apply failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_structural_verify",
        description = "Read-only deterministic engineering verification workflow evaluating 1D static, 2D surface/orthotropic, dynamic modal/time-history, and analysis provenance integrity checks (CHK-01..CHK-16), provenance, and freshness while enforcing the strict Level 7 EngineeringChecked promotion gate."
    )]
    pub async fn cemp_structural_verify(
        &self,
        params: Parameters<tools::StructuralVerifyParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_structural_verify(&self.workspace, &params.0) {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).map_err(|error| {
                    McpError::internal_error(
                        format!("Structural verification serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "Structural verification failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_rfem_analysis_provenance",
        description = "Create, verify, attach to project manifest, or detect stale immutable RFEM static analysis provenance records (cemp.analysis.provenance.v1) without fabricating missing fields."
    )]
    pub async fn cemp_rfem_analysis_provenance(
        &self,
        params: Parameters<tools::RfemAnalysisProvenanceParams>,
    ) -> Result<CallToolResult, McpError> {
        match tools::handle_rfem_analysis_provenance(&self.workspace, &params.0) {
            Ok(report) => {
                let text = serde_json::to_string_pretty(&report).map_err(|error| {
                    McpError::internal_error(
                        format!("RFEM analysis provenance serialization failed: {error}"),
                        None,
                    )
                })?;
                Ok(CallToolResult::success(vec![Content::text(text)]))
            }
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "RFEM analysis provenance failed: {error}"
            ))])),
        }
    }

    #[tool(
        name = "cemp_schedule_build",
        description = "Read-only deterministic CPM scheduling (M7.2) and budget/resource/cash-flow calculation (M7.3) over a canonical ScheduleModel without mutating workspace files or granting EngineeringChecked."
    )]
    pub async fn cemp_schedule_build(
        &self,
        params: Parameters<workflows::scheduling::BuildAndCalculateScheduleParams>,
    ) -> Result<CallToolResult, McpError> {
        let max_out = params
            .0
            .limits
            .as_ref()
            .map(|l| l.max_output_bytes)
            .unwrap_or_else(|| {
                workflows::scheduling::SchedulingMcpLimits::default().max_output_bytes
            });
        let outcome =
            workflows::scheduling::handle_build_and_calculate_schedule(&self.workspace, &params.0);
        workflows::scheduling::encode_tool_outcome("cemp_schedule_build", outcome, max_out)
    }

    #[tool(
        name = "cemp_schedule_validate",
        description = "Read-only domain, CPM/cost feasibility, M7.4 human-review eligibility, and Primavera capability check keeping structural validity, human approval, Primavera ImportReady, and structural EngineeringChecked strictly separate."
    )]
    pub async fn cemp_schedule_validate(
        &self,
        params: Parameters<workflows::scheduling::ValidateScheduleModelParams>,
    ) -> Result<CallToolResult, McpError> {
        let max_out = params
            .0
            .limits
            .as_ref()
            .map(|l| l.max_output_bytes)
            .unwrap_or_else(|| {
                workflows::scheduling::SchedulingMcpLimits::default().max_output_bytes
            });
        let outcome =
            workflows::scheduling::handle_validate_schedule_model(&self.workspace, &params.0);
        workflows::scheduling::encode_tool_outcome("cemp_schedule_validate", outcome, max_out)
    }

    #[tool(
        name = "cemp_schedule_primavera_export",
        description = "Version-aware deterministic Primavera P6 XER or native Oracle P6 XML (PMXML <APIBusinessObjects>, never MS Project XML) export enforcing M7.4 approval gates, workspace-contained atomic writes, overwrite protection, and automatic ArtifactManifest registration."
    )]
    pub async fn cemp_schedule_primavera_export(
        &self,
        params: Parameters<workflows::scheduling::ExportPrimaveraFileParams>,
    ) -> Result<CallToolResult, McpError> {
        let max_out = params
            .0
            .limits
            .as_ref()
            .map(|l| l.max_output_bytes)
            .unwrap_or_else(|| {
                workflows::scheduling::SchedulingMcpLimits::default().max_output_bytes
            });
        let outcome =
            workflows::scheduling::handle_export_primavera_file(&self.workspace, &params.0);
        workflows::scheduling::encode_tool_outcome(
            "cemp_schedule_primavera_export",
            outcome,
            max_out,
        )
    }

    #[tool(
        name = "cemp_schedule_xer_audit",
        description = "Read-only bounded Primavera P6 .xer parser, relational/integrity auditor, and canonical ScheduleModel mapper keeping P6 dates/floats separate from M7.2 recalculated CPM, supporting explicit/Turkish CP1254/CP1252 or heuristic warning decoding, and requiring explicit selected_project_id on multi-project XERs."
    )]
    pub async fn cemp_schedule_xer_audit(
        &self,
        params: Parameters<workflows::scheduling::ReadAndAuditScheduleParams>,
    ) -> Result<CallToolResult, McpError> {
        let max_out = params
            .0
            .limits
            .as_ref()
            .map(|l| l.max_output_bytes)
            .unwrap_or_else(|| {
                workflows::scheduling::SchedulingMcpLimits::default().max_output_bytes
            });
        let outcome =
            workflows::scheduling::handle_read_and_audit_schedule(&self.workspace, &params.0);
        workflows::scheduling::encode_tool_outcome("cemp_schedule_xer_audit", outcome, max_out)
    }

    #[tool(
        name = "cemp_schedule_pmxml_audit",
        description = "Read-only bounded Oracle Primavera P6 PMXML (<APIBusinessObjects>) inventory, DTD/XXE-safe parser, optional local XSD validator, relational integrity auditor, and canonical ScheduleModel mapper keeping host dates separate from M7.2 recalculated CPM."
    )]
    pub async fn cemp_schedule_pmxml_audit(
        &self,
        params: Parameters<workflows::scheduling::ReadAndAuditPmxmlParams>,
    ) -> Result<CallToolResult, McpError> {
        let max_out = params
            .0
            .limits
            .as_ref()
            .map(|l| l.max_output_bytes)
            .unwrap_or_else(|| {
                workflows::scheduling::SchedulingMcpLimits::default().max_output_bytes
            });
        let outcome =
            workflows::scheduling::handle_read_and_audit_pmxml(&self.workspace, &params.0);
        workflows::scheduling::encode_tool_outcome("cemp_schedule_pmxml_audit", outcome, max_out)
    }

    #[tool(
        name = "cemp_schedule_what_if",
        description = "Non-destructive in-memory what-if simulation cloning a baseline ScheduleModel, applying typed duration/status/dependency/constraint/cost changes, recalculating CPM and optional costs, and returning deltas without mutating baseline or workspace."
    )]
    pub async fn cemp_schedule_what_if(
        &self,
        params: Parameters<workflows::scheduling::SimulateWhatIfScenarioParams>,
    ) -> Result<CallToolResult, McpError> {
        let max_out = params
            .0
            .limits
            .as_ref()
            .map(|l| l.max_output_bytes)
            .unwrap_or_else(|| {
                workflows::scheduling::SchedulingMcpLimits::default().max_output_bytes
            });
        let outcome =
            workflows::scheduling::handle_simulate_what_if_scenario(&self.workspace, &params.0);
        workflows::scheduling::encode_tool_outcome("cemp_schedule_what_if", outcome, max_out)
    }

    #[tool(
        name = "cemp_schedule_compare",
        description = "Read-only deterministic ID-based comparison across two canonical ScheduleModels reporting structural diffs, optional CPM finish/float/critical-path deltas, and optional currency-safe cost deltas preserving Unknown vs 0."
    )]
    pub async fn cemp_schedule_compare(
        &self,
        params: Parameters<workflows::scheduling::CompareSchedulesParams>,
    ) -> Result<CallToolResult, McpError> {
        let max_out = params
            .0
            .limits
            .as_ref()
            .map(|l| l.max_output_bytes)
            .unwrap_or_else(|| {
                workflows::scheduling::SchedulingMcpLimits::default().max_output_bytes
            });
        let outcome = workflows::scheduling::handle_compare_schedules(&self.workspace, &params.0);
        workflows::scheduling::encode_tool_outcome("cemp_schedule_compare", outcome, max_out)
    }

    #[tool(
        name = "cemp_schedule_pdf_extract",
        description = "Extract evidence-backed schedule candidates (WBS, activities, dependencies, resources) from a digital PDF via the isolated Python PDF worker into cemp.schedule.extraction_batch.v1, failing closed on encrypted/corrupted/empty/scanned PDFs and enforcing HumanReviewRecord approval before Primavera export."
    )]
    pub async fn cemp_schedule_pdf_extract(
        &self,
        params: Parameters<workflows::scheduling::ExtractPdfScheduleParams>,
    ) -> Result<CallToolResult, McpError> {
        workflows::scheduling::execute_extract_pdf_schedule(
            &self.workspace,
            &self.python_runtime,
            params.0,
        )
        .await
    }

    #[tool(
        name = "cemp_schedule_xer_patch_preview",
        description = "Preview preservation-first Primavera P6 XER patch operations without mutating files, returning row/field diffs and a single-use HMAC approval token."
    )]
    pub async fn cemp_schedule_xer_patch_preview(
        &self,
        params: Parameters<workflows::scheduling::XerPatchPreviewParams>,
    ) -> Result<CallToolResult, McpError> {
        let outcome = workflows::scheduling::handle_xer_patch_preview(&self.workspace, &params.0);
        workflows::scheduling::encode_primavera_hardening_outcome(
            "cemp_schedule_xer_patch_preview",
            outcome,
            params.0.limits.as_ref(),
        )
    }

    #[tool(
        name = "cemp_schedule_xer_patch_apply",
        description = "Apply an approved preservation-first Primavera P6 XER patch transactionally under advisory lock with source SHA-256 verification, atomic commit, independent readback, and manifest registration."
    )]
    pub async fn cemp_schedule_xer_patch_apply(
        &self,
        params: Parameters<workflows::scheduling::XerPatchApplyParams>,
    ) -> Result<CallToolResult, McpError> {
        let outcome = workflows::scheduling::handle_xer_patch_apply(&self.workspace, &params.0);
        workflows::scheduling::encode_primavera_hardening_outcome(
            "cemp_schedule_xer_patch_apply",
            outcome,
            params.0.limits.as_ref(),
        )
    }

    #[tool(
        name = "cemp_schedule_roundtrip_verify",
        description = "Prepare an explicit Primavera P6 Professional GUI operator handoff from a validated baseline .xer/.xml export or verify a P6-reexported schedule against the baseline using CEMP's ID-remap-aware round-trip comparator."
    )]
    pub async fn cemp_schedule_roundtrip_verify(
        &self,
        params: Parameters<workflows::scheduling::ScheduleRoundtripVerifyParams>,
    ) -> Result<CallToolResult, McpError> {
        let outcome =
            workflows::scheduling::handle_schedule_roundtrip_verify(&self.workspace, &params.0);
        workflows::scheduling::encode_primavera_hardening_outcome(
            "cemp_schedule_roundtrip_verify",
            outcome,
            params.0.limits.as_ref(),
        )
    }

    #[tool(
        name = "cemp_schedule_resource_leveling",
        description = "Run deterministic serial priority-based local resource leveling (cemp-heuristic-serial-priority.v1) preserving completed and in-progress work."
    )]
    pub async fn cemp_schedule_resource_leveling(
        &self,
        params: Parameters<workflows::scheduling::ResourceLevelingParams>,
    ) -> Result<CallToolResult, McpError> {
        let outcome = workflows::scheduling::handle_resource_leveling(&params.0);
        workflows::scheduling::encode_primavera_hardening_outcome(
            "cemp_schedule_resource_leveling",
            outcome,
            params.0.limits.as_ref(),
        )
    }

    #[tool(
        name = "cemp_schedule_earned_value",
        description = "Compute deterministic Earned Value Management metrics (PV, EV, AC, BAC, CV, SV, CPI, SPI, ETC, EAC) at Activity, WBS, and Project levels."
    )]
    pub async fn cemp_schedule_earned_value(
        &self,
        params: Parameters<workflows::scheduling::EarnedValueParams>,
    ) -> Result<CallToolResult, McpError> {
        let outcome = workflows::scheduling::handle_earned_value(&params.0);
        workflows::scheduling::encode_primavera_hardening_outcome(
            "cemp_schedule_earned_value",
            outcome,
            params.0.limits.as_ref(),
        )
    }

    #[tool(
        name = "cemp_schedule_controls_preview",
        description = "Preview P6-H5 recurring project controls: baseline assignment, progress updates, GAO/P6 schedule health audit, baseline variance report, and HMAC approval token."
    )]
    pub async fn cemp_schedule_controls_preview(
        &self,
        params: Parameters<workflows::scheduling::ControlsPreviewParams>,
    ) -> Result<CallToolResult, McpError> {
        let outcome = workflows::scheduling::handle_controls_preview(&params.0);
        workflows::scheduling::encode_primavera_hardening_outcome(
            "cemp_schedule_controls_preview",
            outcome,
            params.0.limits.as_ref(),
        )
    }

    #[tool(
        name = "cemp_schedule_controls_apply",
        description = "Apply approved P6-H5 progress updates with HMAC approval token verification and optional atomic workspace snapshot persistence."
    )]
    pub async fn cemp_schedule_controls_apply(
        &self,
        params: Parameters<workflows::scheduling::ControlsApplyParams>,
    ) -> Result<CallToolResult, McpError> {
        let outcome = workflows::scheduling::handle_controls_apply(&self.workspace, &params.0);
        workflows::scheduling::encode_primavera_hardening_outcome(
            "cemp_schedule_controls_apply",
            outcome,
            params.0.limits.as_ref(),
        )
    }

    #[tool(
        name = "cemp_schedule_author_preview",
        description = "Preview P6-H9 project authoring: create from template, copy WBS subtree, bulk change, deterministic Global Change, Reflection 3-way merge, and P6 XLSX lane."
    )]
    pub async fn cemp_schedule_author_preview(
        &self,
        params: Parameters<workflows::scheduling::AuthorPreviewParams>,
    ) -> Result<CallToolResult, McpError> {
        let outcome = workflows::scheduling::handle_author_preview(&params.0);
        workflows::scheduling::encode_primavera_hardening_outcome(
            "cemp_schedule_author_preview",
            outcome,
            params.0.limits.as_ref(),
        )
    }

    #[tool(
        name = "cemp_schedule_author_apply",
        description = "Apply approved P6-H9 authoring operation with HMAC approval token verification and optional atomic workspace state persistence."
    )]
    pub async fn cemp_schedule_author_apply(
        &self,
        params: Parameters<workflows::scheduling::AuthorApplyParams>,
    ) -> Result<CallToolResult, McpError> {
        let outcome = workflows::scheduling::handle_author_apply(&self.workspace, &params.0);
        workflows::scheduling::encode_primavera_hardening_outcome(
            "cemp_schedule_author_apply",
            outcome,
            params.0.limits.as_ref(),
        )
    }

    #[tool(
        name = "cemp_schedule_portfolio_report",
        description = "Build P6-H11 multi-project EPS/OBS portfolio read model, evaluate governance thresholds, and generate headless schedule reports."
    )]
    pub async fn cemp_schedule_portfolio_report(
        &self,
        params: Parameters<workflows::scheduling::PortfolioReportParams>,
    ) -> Result<CallToolResult, McpError> {
        let outcome = workflows::scheduling::handle_portfolio_report(&params.0);
        workflows::scheduling::encode_primavera_hardening_outcome(
            "cemp_schedule_portfolio_report",
            outcome,
            params.0.limits.as_ref(),
        )
    }

    #[tool(
        name = "cemp_primavera_capability_matrix",
        description = "Inspect P6-H12 machine-readable Primavera workflow capability matrix, live P6 Professional local install status, and offline vs operator-handoff boundaries."
    )]
    pub async fn cemp_primavera_capability_matrix(
        &self,
        params: Parameters<workflows::scheduling::PrimaveraCapabilityMatrixParams>,
    ) -> Result<CallToolResult, McpError> {
        let outcome = workflows::scheduling::handle_primavera_capability_matrix(&params.0);
        workflows::scheduling::encode_primavera_hardening_outcome(
            "cemp_primavera_capability_matrix",
            outcome,
            params.0.limits.as_ref(),
        )
    }

    #[tool(
        name = "cemp_blender_scene_inspect",
        description = "Read data-block counts or list scene objects from an open Blender session via the locally installed Blender Lab MCP server."
    )]
    pub async fn cemp_blender_scene_inspect(
        &self,
        params: Parameters<workflows::blender::BlenderSceneInspectParams>,
    ) -> Result<CallToolResult, McpError> {
        Ok(workflows::blender::inspect_scene(&self.workspace, params.0).await)
    }

    #[tool(
        name = "cemp_python_runtime_info",
        description = "Inspect discovered Python interpreter, runtime profile, protocol version, installed packages, and managed worker health without executing arbitrary code."
    )]
    pub async fn cemp_python_runtime_info(
        &self,
        params: Parameters<workflows::python_runtime::PythonRuntimeInfoParams>,
    ) -> Result<CallToolResult, McpError> {
        workflows::python_runtime::handle_python_runtime_info(&self.python_runtime, &params.0).await
    }

    #[tool(
        name = "cemp_python_list_capabilities",
        description = "List registered trusted Python workers and deterministic parametric or scientific operations along with dependency availability."
    )]
    pub async fn cemp_python_list_capabilities(
        &self,
        params: Parameters<workflows::python_runtime::PythonListCapabilitiesParams>,
    ) -> Result<CallToolResult, McpError> {
        workflows::python_runtime::handle_python_list_capabilities(&self.python_runtime, &params.0)
            .await
    }

    #[tool(
        name = "cemp_python_worker_execute",
        description = "Execute a registered, schema-validated Python parametric or scientific operation inside an isolated worker process with typed units, provenance hashes, and explicit verification state (never EngineeringChecked)."
    )]
    pub async fn cemp_python_worker_execute(
        &self,
        params: Parameters<workflows::python_runtime::PythonWorkerExecuteParams>,
    ) -> Result<CallToolResult, McpError> {
        workflows::python_runtime::handle_python_worker_execute(&self.python_runtime, &params.0)
            .await
    }

    #[tool(
        name = "cemp_sap2000_health",
        description = "Probe local CSI SAP2000 Windows STA COM registration and .NET worker health (reports BLOCKED when SAP2000 is not installed; supports explicit allow_mock_host offline contract mode)."
    )]
    pub async fn cemp_sap2000_health(
        &self,
        params: Parameters<workflows::Sap2000HealthParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::handle_sap2000_health_with_slot(
            &self.workspace,
            &self.sap2000_runtime,
            &params.0,
        )
        .await
        {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err)])),
        }
    }

    #[tool(
        name = "cemp_sap2000_reset",
        description = "Shut down and clear the persistent cemp-sap2000-worker slot (e.g., after a Faulted timeout) as an authorized destructive lifecycle operation while preserving unresolved ledger state."
    )]
    pub async fn cemp_sap2000_reset(
        &self,
        _params: Parameters<Sap2000ResetParams>,
    ) -> Result<CallToolResult, McpError> {
        let permission = self.sap2000_reset_permission();
        match workflows::sap2000::handle_sap2000_reset_with_slot(
            &self.workspace,
            &self.sap2000_runtime,
            &permission,
        )
        .await
        {
            Ok(payload) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&payload).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err)])),
        }
    }

    #[tool(
        name = "cemp_sap2000_model_inspect",
        description = "Inspect CSI SAP2000 model metadata, explicit unit presets, and load patterns/cases/combos via the isolated .NET 10 worker."
    )]
    pub async fn cemp_sap2000_model_inspect(
        &self,
        params: Parameters<workflows::Sap2000ModelInspectParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::handle_sap2000_model_inspect_with_slot(
            &self.workspace,
            &self.sap2000_runtime,
            &params.0,
        )
        .await
        {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err)])),
        }
    }

    #[tool(
        name = "cemp_sap2000_analysis_preview",
        description = "Read-only preview of CSI SAP2000 analysis load cases and solver options, issuing a single-use HMAC approval token for cemp_sap2000_analysis_run."
    )]
    pub async fn cemp_sap2000_analysis_preview(
        &self,
        params: Parameters<workflows::Sap2000AnalysisPreviewParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::handle_sap2000_analysis_preview_with_slot(
            &self.workspace,
            &self.sap2000_runtime,
            &params.0,
        )
        .await
        {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err)])),
        }
    }

    #[tool(
        name = "cemp_sap2000_analysis_run",
        description = "Execute bounded CSI SAP2000 analysis cases on an authorized scratch .sdb (requires approved=true and single-use HMAC approval_token; enforces non-idempotent reconciliation guard)."
    )]
    pub async fn cemp_sap2000_analysis_run(
        &self,
        params: Parameters<workflows::Sap2000AnalysisRunParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::handle_sap2000_analysis_run_with_slot(
            &self.workspace,
            &self.sap2000_runtime,
            &params.0,
        )
        .await
        {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err)])),
        }
    }

    #[tool(
        name = "cemp_sap2000_analysis_reconcile",
        description = "Read-only reconcile CSI SAP2000 model lock and GetCaseStatus after an interrupted or timed-out solver run before allowing retries."
    )]
    pub async fn cemp_sap2000_analysis_reconcile(
        &self,
        params: Parameters<workflows::Sap2000AnalysisReconcileParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::handle_sap2000_analysis_reconcile_with_slot(
            &self.workspace,
            &self.sap2000_runtime,
            &params.0,
        )
        .await
        {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err)])),
        }
    }

    #[tool(
        name = "cemp_sap2000_results_preview",
        description = "Read-only preview of finished CSI SAP2000 result cases, load combinations, GetModelIsLocked() status, and .sdb SHA-256."
    )]
    pub async fn cemp_sap2000_results_preview(
        &self,
        params: Parameters<workflows::Sap2000ResultsPreviewParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::handle_sap2000_results_preview_with_slot(
            &self.workspace,
            &self.sap2000_runtime,
            &params.0,
        )
        .await
        {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err)])),
        }
    }

    #[tool(
        name = "cemp_sap2000_results_extract",
        description = "Extract typed CSI SAP2000 results into SI bundles or UI-ready compact 5-section summaries (`detail_level: summary|envelope|full`) with atomic raw JSON disk streaming and stale-model protection."
    )]
    pub async fn cemp_sap2000_results_extract(
        &self,
        params: Parameters<workflows::Sap2000ResultsExtractParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::handle_sap2000_results_extract_with_slot(
            &self.workspace,
            &self.sap2000_runtime,
            &params.0,
        )
        .await
        {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err)])),
        }
    }

    #[tool(
        name = "cemp_sap2000_analysis_provenance",
        description = "Seal a verified CSI SAP2000 result bundle into an immutable cemp.analysis.provenance.v2 record in manifest.json."
    )]
    pub async fn cemp_sap2000_analysis_provenance(
        &self,
        params: Parameters<workflows::Sap2000AnalysisProvenanceParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::handle_sap2000_analysis_provenance(&self.workspace, &params.0) {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err)])),
        }
    }

    #[tool(
        name = "cemp_sap2000_model_preview",
        description = "Read-only preview and plan-hash validation of a typed ExtendedStructuralModel conversion to CSI SAP2000 .sdb, issuing a single-use HMAC approval token."
    )]
    pub async fn cemp_sap2000_model_preview(
        &self,
        params: Parameters<workflows::Sap2000ModelPreviewParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::handle_sap2000_model_preview_with_slot(
            &self.workspace,
            &self.sap2000_runtime,
            &params.0,
        )
        .await
        {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err)])),
        }
    }

    #[tool(
        name = "cemp_sap2000_model_apply",
        description = "Controlled creation or overwrite of an isolated CSI SAP2000 .sdb from ExtendedStructuralModel with single-use HMAC token consumption, backup/rollback, and closed-loop readback verification."
    )]
    pub async fn cemp_sap2000_model_apply(
        &self,
        params: Parameters<workflows::Sap2000ModelApplyParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::handle_sap2000_model_apply_with_slot(
            &self.workspace,
            &self.sap2000_runtime,
            &params.0,
        )
        .await
        {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err)])),
        }
    }

    #[tool(
        name = "cemp_sap2000_capability_matrix",
        description = "Inspect SAP-H0/H10/H11 SAP2000 capability matrix, bilingual Turkish/English discovery index, specialist workflows, scale budgets, and destructive deletion guard."
    )]
    pub async fn cemp_sap2000_capability_matrix(
        &self,
        params: Parameters<workflows::Sap2000CapabilityMatrixParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::handle_sap2000_capability_matrix(&params.0) {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err)])),
        }
    }

    #[tool(
        name = "cemp_sap2000_session_policy",
        description = "Enforce SAP-H1 instance disambiguation, AttachedReadOnly vs OwnedIsolated session rules, transient state restoration, and solve reconciliation gate."
    )]
    pub async fn cemp_sap2000_session_policy(
        &self,
        params: Parameters<workflows::Sap2000SessionPolicyParams>,
    ) -> Result<CallToolResult, McpError> {
        let val = workflows::handle_sap2000_session_policy(&params.0);
        Ok(CallToolResult::success(vec![Content::text(
            serde_json::to_string_pretty(&val).unwrap_or_default(),
        )]))
    }

    #[tool(
        name = "cemp_sap2000_revision_diff",
        description = "Validate SAP-H2 retained-clone model records, semantic snapshot diffs, result invalidation, interchange boundaries, and staged publication."
    )]
    pub async fn cemp_sap2000_revision_diff(
        &self,
        params: Parameters<workflows::Sap2000RevisionDiffParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::handle_sap2000_revision_diff(&params.0) {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err)])),
        }
    }

    #[tool(
        name = "cemp_sap2000_table_query",
        description = "Discover SAP-H3 native table schemas, run bounded paged queries with CSV SHA-256 offload, and execute key-matched Joint Coordinates cross-checks."
    )]
    pub async fn cemp_sap2000_table_query(
        &self,
        params: Parameters<workflows::Sap2000TableQueryParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::handle_sap2000_table_query_with_slot(
            &self.workspace,
            &self.sap2000_runtime,
            &params.0,
        )
        .await
        {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err)])),
        }
    }

    #[tool(
        name = "cemp_sap2000_edit_preview",
        description = "Read-only SAP-H4 preservation-first edit preview returning before/after diffs, dependency impact, invalidated cases, preserved unmanaged attributes, and HMAC approval token."
    )]
    pub async fn cemp_sap2000_edit_preview(
        &self,
        params: Parameters<workflows::Sap2000EditPreviewParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::handle_sap2000_edit_preview(&self.workspace, &params.0) {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err)])),
        }
    }

    #[tool(
        name = "cemp_sap2000_edit_apply",
        description = "Apply SAP-H4 preservation-first edits in an isolated clone under HMAC approval binding, import-log gating, and untouched unmanaged-attribute verification."
    )]
    pub async fn cemp_sap2000_edit_apply(
        &self,
        params: Parameters<workflows::Sap2000EditApplyParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::handle_sap2000_edit_apply_with_slot(
            &self.workspace,
            &self.sap2000_runtime,
            &params.0,
        )
        .await
        {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err)])),
        }
    }

    #[tool(
        name = "cemp_sap2000_mesh_and_loads",
        description = "Verify SAP-H5 frame/area load static resultants, audit mesh & topology without implicit mutation, and build 3-level Coarse/Medium/Fine shell refinement plans."
    )]
    pub async fn cemp_sap2000_mesh_and_loads(
        &self,
        params: Parameters<workflows::Sap2000MeshAndLoadsParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::handle_sap2000_mesh_and_loads(&params.0) {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err)])),
        }
    }

    #[tool(
        name = "cemp_sap2000_case_and_convergence",
        description = "Order SAP-H6 case DAGs and license entitlements, classify solver outcomes, evaluate SAP-H7 3-level mesh convergence, and render row-linked SVG/JSON visual review artifacts."
    )]
    pub async fn cemp_sap2000_case_and_convergence(
        &self,
        params: Parameters<workflows::Sap2000CaseAndConvergenceParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::handle_sap2000_case_and_convergence(&self.workspace, &params.0) {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err)])),
        }
    }

    #[tool(
        name = "cemp_sap2000_native_design",
        description = "Discover SAP-H8 native steel/concrete design codes, enforce analysis-vs-design section freshness gate, and inspect CSI steel/concrete design summaries."
    )]
    pub async fn cemp_sap2000_native_design(
        &self,
        params: Parameters<workflows::Sap2000NativeDesignParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::handle_sap2000_native_design_with_slot(
            &self.workspace,
            &self.sap2000_runtime,
            &params.0,
        )
        .await
        {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err)])),
        }
    }

    #[tool(
        name = "cemp_sap2000_parametric_compare",
        description = "Run SAP-H9 M11 two-revision lineage reconciliation, cross-solver alignment checks, recipe quality gates, and bounded read-only-baseline parametric comparisons."
    )]
    pub async fn cemp_sap2000_parametric_compare(
        &self,
        params: Parameters<workflows::Sap2000ParametricCompareParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::handle_sap2000_parametric_compare_with_slot(
            &self.workspace,
            &self.sap2000_runtime,
            &params.0,
        )
        .await
        {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err)])),
        }
    }

    #[tool(
        name = "cemp_capabilities_search",
        description = "Search CEMP tools and their indexed sub-operations across domain profiles, inspect schema token-budget metrics, and optionally enable or disable profiles in the active MCP session (emitting notifications/tools/list_changed)."
    )]
    pub async fn cemp_capabilities_search(
        &self,
        params: Parameters<catalog::CapabilitiesSearchParams>,
    ) -> Result<CallToolResult, McpError> {
        match catalog::handle_capabilities_search(self, &params.0) {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err)])),
        }
    }

    #[tool(
        name = "cemp_capability_describe",
        description = "Return authoritative catalog metadata, preconditions, risk classification, discrete sub-operations, and live strict JSON Schema for a specific CEMP MCP tool or operation_id, and optionally enable its owning profile in the active MCP session."
    )]
    pub async fn cemp_capability_describe(
        &self,
        params: Parameters<catalog::CapabilityDescribeParams>,
    ) -> Result<CallToolResult, McpError> {
        match catalog::handle_capability_describe(self, &params.0) {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err)])),
        }
    }

    #[tool(
        name = "cemp_dask_inspect_and_validate",
        description = "Parse and validate a DASK engineering-v1 (1.0.0-1.4.0) model, audit designRelations & wallAssemblies continuity, and summarize competition compliance."
    )]
    pub async fn cemp_dask_inspect_and_validate(
        &self,
        params: Parameters<workflows::dask::DaskInspectAndValidateParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::dask::handle_dask_inspect_and_validate(&self.workspace, &params.0) {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err)])),
        }
    }

    #[tool(
        name = "cemp_dask_convert_extended",
        description = "Convert a validated DASK engineering-v1 model with optional lab calibration overrides into an SI ExtendedStructuralModel and reversible DaskEntityIdMap (supports atomic file output for >1 MiB models)."
    )]
    pub async fn cemp_dask_convert_extended(
        &self,
        params: Parameters<workflows::dask::DaskConvertExtendedParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::dask::handle_dask_convert_extended(&self.workspace, &params.0) {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err)])),
        }
    }

    #[tool(
        name = "cemp_dask_reconcile_mass_and_stock",
        description = "Reconcile geometry-derived balsa masses (120/160/220 kg/m^3 or measured), 300-rod/40-sheet stocks, DASK 1,000 g limits, and optional baseline R04 vs candidate layout deltas."
    )]
    pub async fn cemp_dask_reconcile_mass_and_stock(
        &self,
        params: Parameters<workflows::dask::DaskReconcileMassAndStockParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::dask::handle_dask_reconcile_mass_and_stock(&self.workspace, &params.0) {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err)])),
        }
    }

    #[tool(
        name = "cemp_dask_calibration_update",
        description = "Apply laboratory-measured orthotropic balsa properties, specimen masses, joint stiffnesses, or KYH accelerograms into DaskExtendedConversionOptions while preserving Measured vs Estimated provenance."
    )]
    pub async fn cemp_dask_calibration_update(
        &self,
        params: Parameters<workflows::dask::DaskCalibrationUpdateParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::dask::handle_dask_calibration_update(&self.workspace, &params.0) {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err)])),
        }
    }

    #[tool(
        name = "cemp_dask_assembly_schedule",
        description = "Generate a deterministic bottom-up 1,139-part DASK cut-pack and assembly DAG ScheduleModel, run M7 integer-second CPM scheduling, and optionally export ScheduleModel JSON for Primavera P6."
    )]
    pub async fn cemp_dask_assembly_schedule(
        &self,
        params: Parameters<workflows::dask::DaskAssemblyScheduleParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::dask::handle_dask_assembly_schedule(&self.workspace, &params.0) {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err)])),
        }
    }

    #[tool(
        name = "cemp_dask_cross_artifact_verify",
        description = "Register or verify a fail-closed DaskCrossArtifactProvenanceBundle tying DASK JSON, ExtendedStructuralModel, IdMap, Excel XLSX, AutoCAD DWG/DXF, RFEM results, and StructuralVerificationReport to manifest.json."
    )]
    pub async fn cemp_dask_cross_artifact_verify(
        &self,
        params: Parameters<workflows::dask::DaskCrossArtifactVerifyParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::dask::handle_dask_cross_artifact_verify(&self.workspace, &params.0) {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err)])),
        }
    }

    #[tool(
        name = "cemp_m11_workflow_preview",
        description = "Preview M11 cross-application engineering workflow across DXF/AutoCAD, SAP2000/RFEM 6, Excel XLSX, and Primavera P6 schedule/cost data; validates continuity, source hashes, and issues a revision-bound HMAC approval token."
    )]
    pub async fn cemp_m11_workflow_preview(
        &self,
        params: Parameters<workflows::m11::M11WorkflowPreviewParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::m11::handle_m11_workflow_preview(&self.workspace, &params.0) {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err.to_string())])),
        }
    }

    #[tool(
        name = "cemp_m11_workflow_apply",
        description = "Execute approved M11 cross-application workflow under manifest lock with HMAC token verification, step-level recovery state, DXF/XLSX/Primavera/provenance generation, and readback checks."
    )]
    pub async fn cemp_m11_workflow_apply(
        &self,
        params: Parameters<workflows::m11::M11WorkflowApplyParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::m11::handle_m11_workflow_apply(&self.workspace, &params.0) {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err.to_string())])),
        }
    }

    #[tool(
        name = "cemp_m11_workflow_verify",
        description = "Read-only M11 cross-application audit verifying manifest SHA-256 digests, project revision, canonical element ID map, Excel sheets/rows, structural verification, schedule/Primavera artifacts, and provenance chain DAG."
    )]
    pub async fn cemp_m11_workflow_verify(
        &self,
        params: Parameters<workflows::m11::M11WorkflowVerifyParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::m11::handle_m11_workflow_verify(&self.workspace, &params.0) {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err.to_string())])),
        }
    }

    #[tool(
        name = "cemp_m11_project_controls_preview",
        description = "Preview P6-H6/M11 project-controls deliverable bundle (6-sheet cost/S-curve workbook, XER/PMXML export readiness, CAD/BOQ lineage check, revision impact) and issue HMAC approval token."
    )]
    pub async fn cemp_m11_project_controls_preview(
        &self,
        params: Parameters<workflows::m11_project_controls::M11ProjectControlsPreviewParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::m11_project_controls::handle_m11_project_controls_preview(
            &self.workspace,
            &params.0,
        ) {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err.to_string())])),
        }
    }

    #[tool(
        name = "cemp_m11_project_controls_apply",
        description = "Execute approved P6-H6/M11 project-controls bundle atomically under manifest lock: writes ScheduleModel JSON, reconciled 6-sheet Excel workbook, strict XER, structural PMXML, and verifies SHA-256 digests."
    )]
    pub async fn cemp_m11_project_controls_apply(
        &self,
        params: Parameters<workflows::m11_project_controls::M11ProjectControlsApplyParams>,
    ) -> Result<CallToolResult, McpError> {
        match workflows::m11_project_controls::handle_m11_project_controls_apply(
            &self.workspace,
            &params.0,
        ) {
            Ok(val) => Ok(CallToolResult::success(vec![Content::text(
                serde_json::to_string_pretty(&val).unwrap_or_default(),
            )])),
            Err(err) => Ok(CallToolResult::error(vec![Content::text(err.to_string())])),
        }
    }
}

impl ServerHandler for CempServer {
    fn get_info(&self) -> ServerInfo {
        ServerInfo {
            server_info: Implementation {
                name: "cemp-mcp".into(),
                version: env!("CARGO_PKG_VERSION").into(),
            },
            instructions: Some(
                "CEMP (Civil Engineering MCP Platform) - Deterministic civil & structural automation server with selective MCP profiles (CEMP_MCP_PROFILES / --profiles) and dynamic capability discovery."
                    .into(),
            ),
            capabilities: ServerCapabilities::builder()
                .enable_tools()
                .enable_tool_list_changed()
                .build(),
            ..Default::default()
        }
    }

    fn list_tools(
        &self,
        _request: Option<PaginatedRequestParam>,
        _context: RequestContext<RoleServer>,
    ) -> impl Future<Output = Result<ListToolsResult, McpError>> + Send + '_ {
        let tools = self.list_active_tools();
        std::future::ready(Ok(ListToolsResult {
            tools,
            next_cursor: None,
        }))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParam,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        let tool_name = request.name.clone();
        if !self.tool_router.has_route(&tool_name) {
            let tcc = ToolCallContext::new(self, request, context);
            return self.tool_router.call(tcc).await;
        }

        if !self.is_tool_active(tool_name.as_ref()) {
            let owner_profile = self
                .tool_catalog
                .iter()
                .find(|meta| meta.tool_name == tool_name.as_ref())
                .map(|meta| meta.profile.as_str())
                .unwrap_or("unknown");
            return Err(McpError::invalid_params(
                format!(
                    "tool '{}' is inactive in current MCP profiles; owner profile is '{}'. Enable it via cemp_capabilities_search(enable_profiles=[\"{}\"]) or cemp_capability_describe(tool_name=\"{}\", enable_profile=true), or pass --profiles / CEMP_MCP_PROFILES.",
                    tool_name, owner_profile, owner_profile, tool_name
                ),
                None,
            ));
        }

        if matches!(
            tool_name.as_ref(),
            "cemp_system_info" | "cemp_sap2000_reset"
        ) && request
            .arguments
            .as_ref()
            .is_some_and(|args| !args.is_empty())
        {
            return Err(McpError::invalid_params(
                format!(
                    "unexpected field(s) in arguments for parameterless tool '{}'; omit arguments or pass {{}}",
                    tool_name
                ),
                None,
            ));
        }

        let peer = context.peer.clone();
        let profiles_before = if matches!(
            tool_name.as_ref(),
            "cemp_capabilities_search" | "cemp_capability_describe"
        ) {
            Some(self.active_profiles())
        } else {
            None
        };

        if let Some(stats) = self.stdio_tool_stats.clone() {
            let name = tool_name.clone();
            // Keep file locking off the Tokio runtime and telemetry failures out of MCP responses.
            let _ = tokio::task::spawn_blocking(move || stats.record(name.as_ref())).await;
        } else {
            self.tool_call_stats.record(tool_name.as_ref());
        }
        let tcc = ToolCallContext::new(self, request, context);
        let result = self.tool_router.call(tcc).await?;

        if let Some(before) = profiles_before {
            if self.active_profiles() != before {
                let _ = peer.notify_tool_list_changed().await;
            }
        }

        Ok(result)
    }
}

fn resolve_default_sap2000_reset_permission() -> cemp_adapter_api::PermissionContext {
    let denied = env::var("CEMP_SAP2000_RESET_AUTHORIZED")
        .ok()
        .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "false" | "no"))
        || env::var("CEMP_READ_ONLY").ok().is_some_and(|v| {
            matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes")
        });
    if denied {
        cemp_adapter_api::PermissionContext {
            granted_scope: cemp_adapter_api::PermissionScope::ReadOnly,
            approved: false,
            approval_reference: None,
        }
    } else {
        cemp_adapter_api::PermissionContext {
            granted_scope: cemp_adapter_api::PermissionScope::Destructive,
            approved: true,
            approval_reference: Some("host-lifecycle-operator".to_string()),
        }
    }
}

fn resolve_profiles_with_warning() -> BTreeSet<McpProfile> {
    match catalog::resolve_initial_profiles_from_env() {
        Ok(profiles) => profiles,
        Err(err) => {
            eprintln!("warning: invalid CEMP_MCP_PROFILES value ({err}); falling back to 'core'");
            BTreeSet::from([McpProfile::Core])
        }
    }
}

/// Parses optional `--profiles <value>` or `--profiles=<value>` CLI arguments.
pub fn resolve_profiles_arg(args: &[String]) -> Result<Option<BTreeSet<McpProfile>>, String> {
    let mut idx = 0;
    let mut raw_value: Option<String> = None;
    while idx < args.len() {
        let arg = &args[idx];
        if arg == "--profiles" {
            let next = args.get(idx + 1).ok_or_else(|| {
                "missing value after --profiles (expected profile CSV, 'all', or 'minimal')"
                    .to_string()
            })?;
            raw_value = Some(next.clone());
            idx += 2;
            continue;
        }
        if let Some(val) = arg.strip_prefix("--profiles=") {
            raw_value = Some(val.to_string());
        }
        idx += 1;
    }

    match raw_value {
        Some(raw) => McpProfile::parse_profile_list(&raw).map(Some),
        None => Ok(None),
    }
}

pub fn resolve_workspace_dir(args: &[String]) -> Result<PathBuf, String> {
    let mut explicit_workspace = None;
    for (i, arg) in args.iter().enumerate() {
        if arg == "--workspace" || arg == "-w" {
            let value = args
                .get(i + 1)
                .filter(|value| !value.starts_with('-'))
                .ok_or_else(|| format!("{arg} requires a workspace directory"))?;
            explicit_workspace = Some(PathBuf::from(value));
            break;
        }
    }

    let configured_workspace = explicit_workspace.or_else(|| {
        env::var_os("CEMP_WORKSPACE")
            .filter(|value| !value.to_string_lossy().trim().is_empty())
            .map(PathBuf::from)
    });

    let workspace = match configured_workspace {
        Some(path) => path,
        None => default_workspace_dir()?,
    };
    std::fs::create_dir_all(&workspace).map_err(|err| {
        format!(
            "Could not create configured CEMP workspace '{}': {err}",
            workspace.display()
        )
    })?;
    let canonical = workspace.canonicalize().map_err(|err| {
        format!(
            "Could not resolve CEMP workspace '{}': {err}",
            workspace.display()
        )
    })?;
    if !canonical.is_dir() {
        return Err(format!(
            "CEMP workspace is not a directory: {}",
            canonical.display()
        ));
    }
    Ok(canonical)
}

fn default_workspace_dir() -> Result<PathBuf, String> {
    if cfg!(windows) {
        if let Some(local_app_data) = env::var_os("LOCALAPPDATA") {
            return Ok(PathBuf::from(local_app_data).join("CEMP").join("workspace"));
        }
    } else {
        if let Some(xdg_data_home) = env::var_os("XDG_DATA_HOME") {
            return Ok(PathBuf::from(xdg_data_home).join("cemp").join("workspace"));
        }
        if let Some(home) = env::var_os("HOME") {
            return Ok(PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("cemp")
                .join("workspace"));
        }
    }
    Err("No workspace configured. Set CEMP_WORKSPACE or pass --workspace <directory>.".into())
}

#[cfg(test)]
mod workspace_tests {
    use super::resolve_workspace_dir;
    use std::path::PathBuf;

    #[test]
    fn explicit_workspace_is_created_and_canonicalized() {
        let requested =
            std::env::temp_dir().join(format!("cemp_workspace_{}", uuid::Uuid::new_v4()));
        let args = vec![
            "cemp-mcp".to_string(),
            "--workspace".to_string(),
            requested.to_string_lossy().to_string(),
        ];

        let resolved = resolve_workspace_dir(&args).unwrap();
        assert_eq!(resolved, requested.canonicalize().unwrap());
        assert!(resolved.is_dir());
        let _ = std::fs::remove_dir_all(resolved);
    }

    #[test]
    fn missing_workspace_argument_is_rejected() {
        let args = vec!["cemp-mcp".to_string(), "--workspace".to_string()];
        assert!(resolve_workspace_dir(&args).is_err());
    }

    #[test]
    fn resolver_returns_absolute_path() {
        let requested =
            std::env::temp_dir().join(format!("cemp_workspace_{}", uuid::Uuid::new_v4()));
        let args = vec![
            "cemp-mcp".to_string(),
            "-w".to_string(),
            requested.to_string_lossy().to_string(),
        ];
        let resolved: PathBuf = resolve_workspace_dir(&args).unwrap();
        assert!(resolved.is_absolute());
        let _ = std::fs::remove_dir_all(resolved);
    }
}
