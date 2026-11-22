import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import App from "../App";
import type { CempBackendApi } from "../services/tauriApi";
import type {
  AgentClientInfo,
  DesktopLogEntry,
  DesktopSettings,
  ServerStatusSnapshot,
  ToolCatalogResponse,
} from "../types/cemp";

function createMockApi(): {
  api: CempBackendApi;
  setRunning: (running: boolean) => void;
} {
  let serverStatus: ServerStatusSnapshot = {
    state: "STOPPED",
    transport: "streamable_http",
    endpoint: null,
    health_url: null,
    pid: null,
    cemp_version: "0.1.0",
    binary_path: "C:\\cemp\\cemp-mcp.exe",
    binary_source: "dev:target/release",
    workspace_path: "C:\\workspace",
    active_profiles: ["core", "cad"],
    uptime_seconds: null,
    started_at: null,
    last_message: "Server is stopped",
    last_error: null,
    connected_sessions: 0,
    verified_tool_count: null,
    protocol_version: null,
  };

  let settings: DesktopSettings = {
    workspace_path: "C:\\workspace",
    profiles: ["core", "cad"],
    transport_mode: "streamable_http",
    auto_port: true,
    http_port: 43120,
    theme: "dark",
    language: "en",
    autostart: false,
    default_agent_scope: "global",
    agent_server_name: "cemp",
  };

  let agents: AgentClientInfo[] = [
    {
      id: "antigravity",
      name: "Google Antigravity",
      priority: 1,
      installed: true,
      install_path: "C:\\Users\\test\\.gemini\\antigravity",
      supported_on_os: true,
      supported_transports: ["streamable_http", "stdio"],
      preferred_transport: "streamable_http",
      supports_global: true,
      supports_workspace: true,
      global_config_path: "C:\\Users\\test\\.gemini\\config\\mcp_config.json",
      workspace_config_path: "C:\\workspace\\.agents\\mcp_config.json",
      active_config_path: "C:\\Users\\test\\.gemini\\config\\mcp_config.json",
      active_scope: "global",
      configured: false,
      configured_server_name: null,
      configured_endpoint: null,
      configured_transport: null,
      unrelated_server_count: 1,
      status: "NOT_CONFIGURED",
      status_detail: "Antigravity detected; click Connect to Agent.",
      reload_guidance: "Reload MCP Servers in Antigravity.",
      latest_backup: null,
      config_valid: true,
      validation_error: null,
    },
  ];

  const logs: DesktopLogEntry[] = [
    {
      id: 1,
      timestamp: "2026-11-22T12:00:00.000Z",
      level: "INFO",
      subsystem: "desktop",
      message: "CEMP Desktop initialized",
      details: null,
    },
  ];

  const catalog: ToolCatalogResponse = {
    mode: "offline",
    snapshot: {
      schema_version: "cemp.mcp.catalog.v1",
      cemp_version: "0.1.0",
      source_mode: "offline",
      total_tools: 2,
      total_operations: 3,
      active_profiles: ["core", "cad"],
      profile_summaries: [],
      tools: [
        {
          tool_name: "cemp_system_info",
          profile: "core",
          domain: "core",
          integration_id: "core",
          always_loaded: true,
          active: true,
          description: "Inspect host environment and installed engineering software.",
          summary: "Host diagnostics",
          risk_code: "RO",
          risk_class: "read_only",
          permission_scope: "ReadOnly",
          requires_approval: false,
          requires_preview_token: false,
          registers_manifest_artifact: false,
          max_verification_level: "WorkflowVerified",
          paired_tool: null,
          preconditions: [],
          tags: ["system"],
          required_parameters: [],
          optional_parameters: [],
          input_schema: { type: "object", properties: {} },
          operations: [
            {
              operation_id: "core.system_info.host_probe",
              tool_name: "cemp_system_info",
              action_selector: "call",
              summary: "Probe host",
              permission_scope: "ReadOnly",
              risk_class: "read_only",
              tags: ["system"],
            },
          ],
        },
        {
          tool_name: "cemp_dxf_inspect",
          profile: "cad",
          domain: "dxf",
          integration_id: "headless_dxf",
          always_loaded: false,
          active: true,
          description: "Inspect a workspace-contained DXF file.",
          summary: "DXF inspection",
          risk_code: "RO",
          risk_class: "read_only",
          permission_scope: "ReadOnly",
          requires_approval: false,
          requires_preview_token: false,
          registers_manifest_artifact: false,
          max_verification_level: "WorkflowVerified",
          paired_tool: null,
          preconditions: [],
          tags: ["dxf"],
          required_parameters: [
            {
              name: "input_file",
              param_type: "string",
              description: "Workspace-relative DXF path",
              required: true,
            },
          ],
          optional_parameters: [],
          input_schema: {
            type: "object",
            required: ["input_file"],
            properties: { input_file: { type: "string" } },
          },
          operations: [],
        },
      ],
    },
  };

  const api: CempBackendApi = {
    getAppInfo: vi.fn(async () => ({
      app_name: "CEMP Desktop",
      app_version: "0.1.0",
      cemp_version: "0.1.0",
      os: "windows",
      arch: "x86_64",
      config_dir: "C:\\cfg",
      data_dir: "C:\\data",
      log_dir: "C:\\logs",
      backups_dir: "C:\\backups",
    })),
    getServerStatus: vi.fn(async () => serverStatus),
    startServer: vi.fn(async () => {
      serverStatus = {
        ...serverStatus,
        state: "RUNNING",
        endpoint: "http://127.0.0.1:45120/mcp",
        health_url: "http://127.0.0.1:45120/health",
        pid: 4242,
        uptime_seconds: 1,
        verified_tool_count: 2,
        last_message: "Verified MCP handshake (2 tools active)",
      };
      catalog.mode = "live";
      return serverStatus;
    }),
    stopServer: vi.fn(async () => {
      serverStatus = {
        ...serverStatus,
        state: "STOPPED",
        endpoint: null,
        pid: null,
        uptime_seconds: null,
        last_message: "Server stopped cleanly",
      };
      catalog.mode = "offline";
      return serverStatus;
    }),
    restartServer: vi.fn(async () => serverStatus),
    getServerLogs: vi.fn(async () => logs),
    clearServerLogs: vi.fn(async () => {}),
    getToolCatalog: vi.fn(async () => ({ ...catalog })),
    getToolDetails: vi.fn(async (name) => catalog.snapshot.tools.find((t) => t.tool_name === name)!),
    getIntegrations: vi.fn(async () => ({
      schema_version: "cemp.desktop.integrations.v1",
      cemp_version: "0.1.0",
      os: "windows",
      arch: "x86_64",
      workspace_path: settings.workspace_path,
      dotnet_runtime_installed: true,
      dotnet_sdk_installed: true,
      python_runtime_available: true,
      python_version: "3.12.0",
      total_integrations: 1,
      detected_applications_count: 0,
      available_workers_count: 1,
      integrations: [
        {
          id: "autocad",
          name: "Autodesk AutoCAD",
          category: "CAD / Drafting",
          profile: "cad",
          cemp_supported: true,
          supported_oses: ["windows"],
          os_supported: true,
          installed_on_machine: false,
          detected_version: null,
          detected_path: null,
          worker_available: true,
          worker_path: "C:\\Cemp.AutoCad.Worker.exe",
          runtime_available: true,
          runtime_details: ".NET Runtime available",
          connected_and_operational: false,
          configuration_required: false,
          configuration_requirements: ["Licensed Autodesk AutoCAD on Windows"],
          status_code: "NOT_INSTALLED",
          explanation: "AutoCAD is not installed on this machine.",
          related_tool_count: 14,
        },
      ],
    })),
    getProfiles: vi.fn(async () => [
      { id: "core", label: "Core", description: "Core tools" },
      { id: "cad", label: "CAD / DXF", description: "CAD tools" },
    ]),
    getSettings: vi.fn(async () => settings),
    updateSettings: vi.fn(async (next) => {
      settings = next;
      return settings;
    }),
    selectWorkspace: vi.fn(async (ws) => {
      settings = { ...settings, workspace_path: ws };
      return settings;
    }),
    pickWorkspaceDirectory: vi.fn(async () => null),
    openConfigDir: vi.fn(async () => {}),
    detectAgentClients: vi.fn(async () => agents),
    getAgentStatus: vi.fn(async () => agents[0]),
    connectAgent: vi.fn(async () => {
      agents = [
        {
          ...agents[0],
          configured: true,
          configured_server_name: "cemp",
          configured_endpoint: "http://127.0.0.1:45120/mcp",
          status: "RESTART_REQUIRED",
          status_detail: "Configuration installed. Reload Antigravity.",
        },
      ];
      return {
        client: agents[0],
        backup: {
          backup_id: "agy-bak-1",
          client_id: "antigravity" as const,
          target_path: agents[0].global_config_path!,
          backup_path: "C:\\backups\\agy.bak",
          created_at: "2026-11-22T12:00:00Z",
          existed_before: true,
        },
        action_taken: "installed",
        requires_restart: true,
        message: "CEMP entry 'cemp' installed in Antigravity.",
      };
    }),
    disconnectAgent: vi.fn(async () => {
      agents = [
        {
          ...agents[0],
          configured: false,
          status: "NOT_CONFIGURED",
        },
      ];
      return {
        client: agents[0],
        backup: {
          backup_id: "agy-bak-2",
          client_id: "antigravity" as const,
          target_path: agents[0].global_config_path!,
          backup_path: "C:\\backups\\agy2.bak",
          created_at: "2026-11-22T12:01:00Z",
          existed_before: true,
        },
        action_taken: "disconnected",
        requires_restart: true,
        message: "Removed 'cemp' from Antigravity.",
      };
    }),
    validateAgentConfiguration: vi.fn(async () => ({
      client_id: "antigravity" as const,
      config_path: "C:\\Users\\test\\.gemini\\config\\mcp_config.json",
      exists: true,
      valid_json: true,
      has_cemp_entry: true,
      entry_matches_server: true,
      unrelated_entries: ["other-server"],
      errors: [],
    })),
    restoreAgentConfiguration: vi.fn(async () => agents[0]),
    onServerStatus: vi.fn(async () => () => {}),
    onLogEntry: vi.fn(async () => () => {}),
    onAgentChanged: vi.fn(async () => () => {}),
  };

  return {
    api,
    setRunning: () => {},
  };
}

describe("CEMP Desktop UI", () => {
  it("renders dashboard and transitions server status on Start/Stop", async () => {
    const { api } = createMockApi();
    render(<App api={api} />);

    await waitFor(() => {
      expect(screen.getByText("MCP Server Control")).toBeInTheDocument();
    });
    expect(screen.getAllByText("STOPPED").length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole("button", { name: /Start Server/i }));
    await waitFor(() => {
      expect(screen.getAllByText("RUNNING").length).toBeGreaterThan(0);
    });
    expect(screen.getAllByText("http://127.0.0.1:45120/mcp").length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole("button", { name: /Stop Server/i }));
    await waitFor(() => {
      expect(screen.getAllByText("STOPPED").length).toBeGreaterThan(0);
    });
  });

  it("filters Tool Catalog and displays required parameters and JSON schema", async () => {
    const { api } = createMockApi();
    render(<App api={api} />);

    await waitFor(() => screen.getByRole("button", { name: /Tool Catalog/i }));
    fireEvent.click(screen.getByRole("button", { name: /Tool Catalog/i }));

    await waitFor(() => {
      expect(screen.getByText("OFFLINE CANONICAL REGISTRY")).toBeInTheDocument();
    });

    const searchInput = screen.getByLabelText("Search MCP tools");
    fireEvent.change(searchInput, { target: { value: "dxf" } });

    expect(screen.getAllByText("cemp_dxf_inspect").length).toBeGreaterThan(0);
    expect(screen.getByText("input_file")).toBeInTheDocument();
    expect(screen.getByText("JSON Input Schema")).toBeInTheDocument();
  });

  it("authorizes and runs one-click Antigravity connect and disconnect", async () => {
    const { api } = createMockApi();
    render(<App api={api} />);

    await waitFor(() => screen.getByRole("button", { name: /Integrations/i }));
    fireEvent.click(screen.getByRole("button", { name: /Integrations/i }));

    await waitFor(() => {
      expect(screen.getByText("Google Antigravity")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole("button", { name: /Connect to Agent/i }));
    expect(
      screen.getByText(/Authorize Google Antigravity Configuration Change/i)
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: /Authorize & Connect/i }));
    await waitFor(() => {
      expect(screen.getByText("RESTART_REQUIRED")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole("button", { name: /Disconnect/i }));
    fireEvent.click(screen.getByRole("button", { name: /Remove CEMP Entry/i }));
    await waitFor(() => {
      expect(screen.getByText("NOT_CONFIGURED")).toBeInTheDocument();
    });
  });

  it("renders Logs and validates Settings", async () => {
    const { api } = createMockApi();
    render(<App api={api} />);

    await waitFor(() => screen.getByRole("button", { name: /Logs/i }));
    fireEvent.click(screen.getByRole("button", { name: /Logs/i }));
    expect(screen.getByText(/CEMP Desktop initialized/i)).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: /Settings/i }));
    const wsInput = screen.getByLabelText("Workspace path");
    fireEvent.change(wsInput, { target: { value: "" } });
    fireEvent.click(screen.getByRole("button", { name: /Save Settings/i }));
    expect(screen.getByText(/Workspace path cannot be empty/i)).toBeInTheDocument();
  });
});
