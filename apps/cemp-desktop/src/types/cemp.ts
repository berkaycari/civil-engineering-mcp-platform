export type AppScreen = "home" | "tools" | "agents" | "settings";

export type ServerLifecycleState =
  | "STOPPED"
  | "STARTING"
  | "RUNNING"
  | "STOPPING"
  | "FAILED";

export interface AttributedSessionInfo {
  session_id: string;
  client_name?: string | null;
  client_version?: string | null;
  connected_at: string;
  last_seen_at: string;
}

export interface ToolCallCount {
  tool_name: string;
  count: number;
}

export interface ServerStatusSnapshot {
  state: ServerLifecycleState;
  transport: string;
  endpoint: string | null;
  health_url: string | null;
  pid: number | null;
  cemp_version: string;
  binary_path: string | null;
  binary_source: string;
  workspace_path: string;
  active_profiles: string[];
  uptime_seconds: number | null;
  started_at: string | null;
  last_message: string | null;
  last_error: string | null;
  connected_sessions: number;
  active_sessions?: AttributedSessionInfo[];
  total_tool_calls?: number;
  tool_call_counts?: ToolCallCount[];
  stdio_tool_call_counts?: ToolCallCount[];
  verified_tool_count: number | null;
  protocol_version: string | null;
}

export interface AppInfoResponse {
  app_name: string;
  app_version: string;
  cemp_version: string;
  os: string;
  arch: string;
  config_dir: string;
  data_dir: string;
  log_dir: string;
  backups_dir: string;
  blender_addon_bundled?: boolean;
}

export interface SupportSummaryResponse {
  generated_at: string;
  app_version: string;
  cemp_version: string;
  os: string;
  arch: string;
  active_profiles: string[];
  host_summary: string[];
  redacted_text: string;
}

export interface ProfileOptionInfo {
  id: string;
  label: string;
  description: string;
  tool_count?: number;
  operation_count?: number;
  focused_default?: boolean;
}

export type DesktopTheme = "system" | "dark" | "light";
export type TransportPreference = "streamable_http" | "stdio";
export type AgentScope = "global" | "workspace";

export interface DesktopSettings {
  settings_version: number;
  workspace_path: string;
  profiles: string[];
  transport_mode: TransportPreference;
  auto_port: boolean;
  http_port: number;
  theme: DesktopTheme;
  language: string;
  autostart: boolean;
  default_agent_scope: AgentScope;
  agent_server_name: string;
  agent_config_paths?: Record<string, string>;
}

export interface DesktopLogEntry {
  id: number;
  timestamp: string;
  level: "DEBUG" | "INFO" | "WARN" | "ERROR";
  subsystem: string;
  message: string;
  details?: string | null;
}

export interface ToolParameterInfo {
  name: string;
  param_type: string;
  description: string | null;
  required: boolean;
}

export interface OperationDescriptor {
  operation_id: string;
  tool_name: string;
  action_selector: string;
  summary: string;
  permission_scope: string;
  risk_class: string;
  tags: string[];
}

export interface CatalogToolDetail {
  tool_name: string;
  profile: string;
  domain: string;
  integration_id: string;
  always_loaded: boolean;
  active: boolean;
  description: string;
  summary: string;
  risk_code: string;
  risk_class: string;
  permission_scope: string;
  requires_approval: boolean;
  requires_preview_token: boolean;
  registers_manifest_artifact: boolean;
  max_verification_level: string;
  paired_tool: string | null;
  preconditions: string[];
  tags: string[];
  required_parameters: ToolParameterInfo[];
  optional_parameters: ToolParameterInfo[];
  input_schema: Record<string, unknown>;
  operations: OperationDescriptor[];
}

export interface ProfileSummary {
  profile: string;
  active: boolean;
  tool_count: number;
  operation_count: number;
  tool_names: string[];
}

export interface CatalogSnapshotReport {
  schema_version: string;
  cemp_version: string;
  source_mode: string;
  total_tools: number;
  total_operations: number;
  active_profiles: string[];
  profile_summaries: ProfileSummary[];
  tools: CatalogToolDetail[];
}

export interface ToolCatalogResponse {
  mode: "live" | "offline";
  snapshot: CatalogSnapshotReport;
}

export interface IntegrationInventoryItem {
  id: string;
  name: string;
  category: string;
  profile: string;
  cemp_supported: boolean;
  supported_oses: string[];
  os_supported: boolean;
  installed_on_machine: boolean;
  detected_version: string | null;
  detected_path: string | null;
  worker_available: boolean;
  worker_path: string | null;
  runtime_available: boolean;
  runtime_details: string;
  connected_and_operational: boolean;
  installation_status?: string;
  connectivity_status?: string;
  capability_status?: string;
  capability_notes?: string[];
  configuration_required: boolean;
  configuration_requirements: string[];
  status_code: string;
  explanation: string;
  related_tool_count: number;
}

export interface PlatformIntegrationsReport {
  schema_version: string;
  cemp_version: string;
  os: string;
  arch: string;
  workspace_path: string;
  dotnet_runtime_installed: boolean;
  dotnet_sdk_installed: boolean;
  python_runtime_available: boolean;
  python_version: string | null;
  total_integrations: number;
  detected_applications_count: number;
  available_workers_count: number;
  integrations: IntegrationInventoryItem[];
}

export type AgentClientId =
  | "antigravity"
  | "claude_code"
  | "claude_desktop"
  | "cursor"
  | "vscode"
  | "openai_codex"
  | "gemini_cli"
  | "opencode";

export type AgentConnectionStatus =
  | "NOT_INSTALLED"
  | "DETECTED"
  | "NOT_CONFIGURED"
  | "CONFIGURATION_INSTALLED"
  | "RESTART_REQUIRED"
  | "CONNECTED"
  | "CONNECTION_FAILED"
  | "UNSUPPORTED";

export interface AgentBackupRecord {
  backup_id: string;
  client_id: AgentClientId;
  target_path: string;
  backup_path: string;
  created_at: string;
  existed_before: boolean;
}

export interface AgentClientInfo {
  id: AgentClientId;
  name: string;
  priority: number;
  installed: boolean;
  install_path: string | null;
  supported_on_os: boolean;
  supported_transports: string[];
  preferred_transport: string;
  supports_global: boolean;
  supports_workspace: boolean;
  global_config_path: string | null;
  workspace_config_path: string | null;
  active_config_path: string | null;
  example_global_config_path?: string | null;
  example_workspace_config_path?: string | null;
  active_scope: AgentScope;
  configured: boolean;
  configured_server_name: string | null;
  configured_endpoint: string | null;
  configured_transport: string | null;
  unrelated_server_count: number;
  status: AgentConnectionStatus;
  status_detail: string;
  reload_guidance: string;
  latest_backup: AgentBackupRecord | null;
  config_valid: boolean;
  validation_error: string | null;
}

export interface ConnectAgentRequest {
  client_id: AgentClientId;
  scope: AgentScope;
  workspace_path: string;
  server_name?: string | null;
  authorized: boolean;
  overwrite_existing: boolean;
  prefer_codex_http?: boolean;
  config_path_override?: string | null;
}

export interface ConnectAgentResult {
  client: AgentClientInfo;
  backup: AgentBackupRecord;
  action_taken: string;
  requires_restart: boolean;
  message: string;
}

export interface DisconnectAgentRequest {
  client_id: AgentClientId;
  scope: AgentScope;
  workspace_path: string;
  server_name?: string | null;
  authorized: boolean;
  config_path_override?: string | null;
}

export interface AgentConfigValidationReport {
  client_id: AgentClientId;
  config_path: string;
  exists: boolean;
  valid_json: boolean;
  has_cemp_entry: boolean;
  entry_matches_server: boolean;
  unrelated_entries: string[];
  errors: string[];
}

export interface UpdateCheckResult {
  available: boolean;
  offline: boolean;
  feed_status?: string;
  feed_detail?: string | null;
  current_version: string;
  latest_version: string | null;
  notes: string | null;
  published_at: string | null;
}

export interface UpdateProgressEvent {
  downloaded: number;
  total: number | null;
}
