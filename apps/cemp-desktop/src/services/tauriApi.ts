import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import type {
  AgentClientId,
  AgentClientInfo,
  AgentConfigValidationReport,
  AgentScope,
  AppInfoResponse,
  CatalogToolDetail,
  ConnectAgentRequest,
  ConnectAgentResult,
  DesktopLogEntry,
  DesktopSettings,
  DisconnectAgentRequest,
  PlatformIntegrationsReport,
  ProfileOptionInfo,
  ServerStatusSnapshot,
  SupportSummaryResponse,
  ToolCatalogResponse,
  UpdateCheckResult,
  UpdateProgressEvent,
} from "../types/cemp";

export interface CempBackendApi {
  getAppInfo(): Promise<AppInfoResponse>;
  getSupportSummary(): Promise<SupportSummaryResponse>;
  getServerStatus(): Promise<ServerStatusSnapshot>;
  startServer(): Promise<ServerStatusSnapshot>;
  stopServer(): Promise<ServerStatusSnapshot>;
  restartServer(): Promise<ServerStatusSnapshot>;
  getServerLogs(): Promise<DesktopLogEntry[]>;
  clearServerLogs(): Promise<void>;
  getToolCatalog(): Promise<ToolCatalogResponse>;
  getToolDetails(toolName: string): Promise<CatalogToolDetail>;
  getIntegrations(): Promise<PlatformIntegrationsReport>;
  getProfiles(): Promise<ProfileOptionInfo[]>;
  getSettings(): Promise<DesktopSettings>;
  updateSettings(settings: DesktopSettings): Promise<DesktopSettings>;
  selectWorkspace(workspacePath: string): Promise<DesktopSettings>;
  pickWorkspaceDirectory(defaultPath?: string): Promise<string | null>;
  pickAgentConfigFile(defaultPath?: string): Promise<string | null>;
  openConfigDir(): Promise<void>;
  revealBlenderAddon(): Promise<void>;
  openLogDir(): Promise<void>;
  checkForUpdate(): Promise<UpdateCheckResult>;
  installUpdate(): Promise<void>;
  detectAgentClients(): Promise<AgentClientInfo[]>;
  detectAgentClientsForScope(scope: AgentScope): Promise<AgentClientInfo[]>;
  getAgentStatus(clientId: AgentClientId, scope: AgentScope): Promise<AgentClientInfo>;
  reloadAgentStatus(clientId: AgentClientId, scope: AgentScope): Promise<AgentClientInfo>;
  connectAgent(request: ConnectAgentRequest): Promise<ConnectAgentResult>;
  disconnectAgent(request: DisconnectAgentRequest): Promise<ConnectAgentResult>;
  validateAgentConfiguration(
    clientId: AgentClientId,
    scope: AgentScope
  ): Promise<AgentConfigValidationReport>;
  restoreAgentConfiguration(
    backupId: string,
    scope: AgentScope
  ): Promise<AgentClientInfo>;
  onServerStatus(cb: (snapshot: ServerStatusSnapshot) => void): Promise<UnlistenFn>;
  onAgentChanged(cb: (client: AgentClientInfo) => void): Promise<UnlistenFn>;
  onUpdateProgress(cb: (progress: UpdateProgressEvent) => void): Promise<UnlistenFn>;
}

export const tauriApi: CempBackendApi = {
  getAppInfo: () => invoke<AppInfoResponse>("get_app_info"),
  getSupportSummary: () => invoke<SupportSummaryResponse>("get_support_summary"),
  getServerStatus: () => invoke<ServerStatusSnapshot>("get_server_status"),
  startServer: () => invoke<ServerStatusSnapshot>("start_server"),
  stopServer: () => invoke<ServerStatusSnapshot>("stop_server"),
  restartServer: () => invoke<ServerStatusSnapshot>("restart_server"),
  getServerLogs: () => invoke<DesktopLogEntry[]>("get_server_logs"),
  clearServerLogs: () => invoke<void>("clear_server_logs"),
  getToolCatalog: () => invoke<ToolCatalogResponse>("get_tool_catalog"),
  getToolDetails: (toolName: string) =>
    invoke<CatalogToolDetail>("get_tool_details", { toolName }),
  getIntegrations: () => invoke<PlatformIntegrationsReport>("get_integrations"),
  getProfiles: () => invoke<ProfileOptionInfo[]>("get_profiles"),
  getSettings: () => invoke<DesktopSettings>("get_settings"),
  updateSettings: (settings: DesktopSettings) =>
    invoke<DesktopSettings>("update_settings", { settings }),
  selectWorkspace: (workspacePath: string) =>
    invoke<DesktopSettings>("select_workspace", { workspacePath }),
  pickWorkspaceDirectory: async (defaultPath?: string) => {
    const selected = await openDialog({
      directory: true,
      multiple: false,
      defaultPath,
      title: "Select CEMP Engineering Workspace",
    });
    return typeof selected === "string" ? selected : null;
  },
  pickAgentConfigFile: async (defaultPath?: string) => {
    const selected = await openDialog({
      directory: false,
      multiple: false,
      defaultPath,
      title: "Select Agent MCP Configuration File",
      filters: [
        { name: "MCP Config (JSON / TOML)", extensions: ["json", "toml"] },
      ],
    });
    return typeof selected === "string" ? selected : null;
  },
  openConfigDir: () => invoke<void>("open_config_dir"),
  revealBlenderAddon: () => invoke<void>("reveal_blender_addon"),
  openLogDir: () => invoke<void>("open_log_dir"),
  checkForUpdate: () => invoke<UpdateCheckResult>("check_for_update"),
  installUpdate: () => invoke<void>("install_update"),
  detectAgentClients: () => invoke<AgentClientInfo[]>("detect_agent_clients"),
  detectAgentClientsForScope: (scope: AgentScope) =>
    invoke<AgentClientInfo[]>("detect_agent_clients_for_scope", { scope }),
  getAgentStatus: (clientId: AgentClientId, scope: AgentScope) =>
    invoke<AgentClientInfo>("get_agent_status", { clientId, scope }),
  reloadAgentStatus: (clientId: AgentClientId, scope: AgentScope) =>
    invoke<AgentClientInfo>("reload_agent_status", { clientId, scope }),
  connectAgent: (request: ConnectAgentRequest) =>
    invoke<ConnectAgentResult>("connect_agent", { request }),
  disconnectAgent: (request: DisconnectAgentRequest) =>
    invoke<ConnectAgentResult>("disconnect_agent", { request }),
  validateAgentConfiguration: (clientId: AgentClientId, scope: AgentScope) =>
    invoke<AgentConfigValidationReport>("validate_agent_configuration", {
      clientId,
      scope,
    }),
  restoreAgentConfiguration: (backupId: string, scope: AgentScope) =>
    invoke<AgentClientInfo>("restore_agent_configuration", { backupId, scope }),
  onServerStatus: (cb) =>
    listen<ServerStatusSnapshot>("cemp://server-status", (ev) => cb(ev.payload)),
  onAgentChanged: (cb) =>
    listen<AgentClientInfo>("cemp://agent-changed", (ev) => cb(ev.payload)),
  onUpdateProgress: (cb) =>
    listen<UpdateProgressEvent>("cemp://update-progress", (ev) => cb(ev.payload)),
};
