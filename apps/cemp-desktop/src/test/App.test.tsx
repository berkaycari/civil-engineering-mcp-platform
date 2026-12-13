import { describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import App from "../App";
import { IntegrationStrip } from "../components/IntegrationStrip";
import { getTranslations } from "../i18n/translations";
import type { CempBackendApi } from "../services/tauriApi";
import type {
  AgentClientInfo,
  DesktopSettings,
  ServerStatusSnapshot,
  ToolCatalogResponse,
  UpdateCheckResult,
} from "../types/cemp";

function createMockApi(
  updateOverride?: Partial<UpdateCheckResult>
): CempBackendApi {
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
    settings_version: 1,
    workspace_path: "C:\\workspace",
    profiles: ["core", "cad"],
    transport_mode: "streamable_http",
    auto_port: false,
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
      example_global_config_path: "C:\\Users\\test\\.gemini\\config\\mcp_config.json",
      example_workspace_config_path: "C:\\workspace\\.agents\\mcp_config.json",
      active_scope: "global",
      configured: false,
      configured_server_name: null,
      configured_endpoint: null,
      configured_transport: null,
      unrelated_server_count: 1,
      status: "NOT_CONFIGURED",
      status_detail: "Antigravity detected.",
      reload_guidance: "Reload MCP Servers in Antigravity.",
      latest_backup: null,
      config_valid: true,
      validation_error: null,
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
          operations: [],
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

  const defaultUpdate: UpdateCheckResult = {
    available: false,
    offline: true,
    current_version: "0.1.0",
    latest_version: null,
    notes: null,
    published_at: null,
    ...updateOverride,
  };

  return {
    getAppInfo: vi.fn(async () => ({
      app_name: "Civil Engineering MCP Platform",
      app_version: "0.1.0",
      cemp_version: "0.1.0",
      os: "windows",
      arch: "x86_64",
      config_dir: "C:\\cfg",
      data_dir: "C:\\data",
      log_dir: "C:\\logs",
      backups_dir: "C:\\backups",
    })),
    getSupportSummary: vi.fn(async () => ({
      generated_at: "2026-12-05T00:00:00Z",
      app_version: "0.4.1",
      cemp_version: "0.4.1",
      os: "windows",
      arch: "x86_64",
      active_profiles: ["core", "cad"],
      host_summary: ["AutoCAD: detected", "SAP2000: detected"],
      redacted_text:
        "CEMP Support Summary\nWorkspace: <USERPROFILE>\\workspace\nHost Detection: AutoCAD: detected",
    })),
    getServerStatus: vi.fn(async () => serverStatus),
    startServer: vi.fn(async () => {
      serverStatus = {
        ...serverStatus,
        state: "RUNNING",
        endpoint: "http://127.0.0.1:43120/mcp",
        health_url: "http://127.0.0.1:43120/health",
        pid: 4242,
        uptime_seconds: 1,
        verified_tool_count: 2,
        last_message: "Verified MCP handshake",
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
    getServerLogs: vi.fn(async () => []),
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
      total_integrations: 2,
      detected_applications_count: 1,
      available_workers_count: 2,
      integrations: [
        {
          id: "autocad",
          name: "Autodesk AutoCAD",
          category: "CAD",
          profile: "cad",
          cemp_supported: true,
          supported_oses: ["windows"],
          os_supported: true,
          installed_on_machine: false,
          detected_version: null,
          detected_path: null,
          worker_available: true,
          worker_path: null,
          runtime_available: true,
          runtime_details: "OK",
          connected_and_operational: false,
          configuration_required: false,
          configuration_requirements: [],
          status_code: "NOT_INSTALLED",
          explanation: "Not installed",
          related_tool_count: 14,
        },
        {
          id: "headless_dxf",
          name: "Headless DXF",
          category: "CAD",
          profile: "cad",
          cemp_supported: true,
          supported_oses: ["windows"],
          os_supported: true,
          installed_on_machine: true,
          detected_version: "0.1.0",
          detected_path: null,
          worker_available: true,
          worker_path: null,
          runtime_available: true,
          runtime_details: "OK",
          connected_and_operational: true,
          configuration_required: false,
          configuration_requirements: [],
          status_code: "OPERATIONAL",
          explanation: "Ready",
          related_tool_count: 5,
        },
      ],
    })),
    getProfiles: vi.fn(async () => [
      { id: "core", label: "Core", description: "Core tools" },
      { id: "cad", label: "CAD", description: "CAD tools" },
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
    pickAgentConfigFile: vi.fn(async () => null),
    openConfigDir: vi.fn(async () => {}),
    revealBlenderAddon: vi.fn(async () => {}),
    openLogDir: vi.fn(async () => {}),
    checkForUpdate: vi.fn(async () => defaultUpdate),
    installUpdate: vi.fn(async () => {}),
    detectAgentClients: vi.fn(async () => agents),
    detectAgentClientsForScope: vi.fn(async (scope) =>
      agents.map((a) => ({ ...a, active_scope: scope }))
    ),
    getAgentStatus: vi.fn(async () => agents[0]),
    reloadAgentStatus: vi.fn(async (clientId, scope) => {
      const target = agents.find((a) => a.id === clientId) ?? agents[0];
      return {
        ...target,
        active_scope: scope,
        status: "CONNECTED" as const,
        status_detail: "Verified live MCP HTTP session for Google Antigravity.",
      };
    }),
    connectAgent: vi.fn(async () => {
      agents = [
        {
          ...agents[0],
          configured: true,
          configured_server_name: "cemp",
          configured_endpoint: "http://127.0.0.1:43120/mcp",
          status: "RESTART_REQUIRED",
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
        message: "Installed",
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
        message: "Removed",
      };
    }),
    validateAgentConfiguration: vi.fn(async () => ({
      client_id: "antigravity" as const,
      config_path: "C:\\cfg\\mcp_config.json",
      exists: true,
      valid_json: true,
      has_cemp_entry: true,
      entry_matches_server: true,
      unrelated_entries: [],
      errors: [],
    })),
    restoreAgentConfiguration: vi.fn(async () => agents[0]),
    onServerStatus: vi.fn(async () => () => {}),
    onAgentChanged: vi.fn(async () => () => {}),
    onUpdateProgress: vi.fn(async () => () => {}),
  };
}

describe("CEMP Desktop Stitch UI", () => {
  it("shows the logo and tool count and toggles the server via the dial", async () => {
    const api = createMockApi();
    render(<App api={api} />);
    expect(screen.getByText("Scanning integrations…")).toBeInTheDocument();

    await waitFor(() => {
      expect(screen.getByText("2 Tools")).toBeInTheDocument();
    });
    expect(screen.getByRole("img", { name: "Civil Engineering MCP Platform" })).toBeVisible();

    fireEvent.click(screen.getAllByRole("button", { name: "Start" })[0]);
    await waitFor(() => {
      expect(screen.getByText("Server Active")).toBeInTheDocument();
      expect(screen.getByText("127.0.0.1:43120")).toBeInTheDocument();
    });

    fireEvent.click(screen.getAllByRole("button", { name: "Stop" })[0]);
    await waitFor(() => {
      expect(screen.getByText("Server Stopped")).toBeInTheDocument();
    });
  });

  it("keeps public integration cards visible while scanning and shows their results", async () => {
    const api = createMockApi();
    const report = await api.getIntegrations();
    const [host, engine] = report.integrations;
    api.getIntegrations = async () => ({
      ...report,
      integrations: [
        { ...host, installed_on_machine: true, status_code: "WORKER_MISSING" },
        { ...engine, id: "excel", name: "Microsoft Excel", installed_on_machine: false },
        { ...host, id: "rfem", name: "Dlubal RFEM 6" },
        { ...host, id: "sap2000", name: "CSI SAP2000" },
        { ...host, id: "primavera", name: "Oracle Primavera P6" },
        { ...host, id: "blender", name: "Blender", installed_on_machine: false, worker_available: true },
        { ...engine, id: "structural_dask", name: "Structural Verification & DASK" },
      ],
    });
    vi.useFakeTimers();
    try {
      render(<App api={api} />);
      await act(async () => vi.advanceTimersByTimeAsync(2399));
      const group = screen.getByRole("group", { name: "Integrations" });
      const scanningList = within(group).getByRole("list");
      expect(scanningList).toHaveAttribute("aria-busy", "true");
      expect(group.querySelector(".integration-copy")).toHaveAttribute("aria-hidden", "true");
      expect(within(group).getByRole("status")).toHaveTextContent("Scanning integrations…");
      expect(within(scanningList).getByText("AutoCAD")).toBeVisible();
      expect(within(scanningList).getByText("AutoCAD").closest("li")).toHaveAttribute("title", "Scanning integrations…");
      expect(within(scanningList).getByText("Blender")).toBeVisible();
      expect(scanningList.querySelector(".lucide-check")).not.toBeInTheDocument();
      expect(within(group).queryByText(/DASK/)).not.toBeInTheDocument();
      expect(screen.queryByTitle(/Autodesk AutoCAD: Installation detected/)).not.toBeInTheDocument();

      await act(async () => vi.advanceTimersByTimeAsync(1));
      const visibleList = within(group).getByRole("list");
      expect(within(visibleList).getByText("Primavera")).toBeVisible();
      expect(within(visibleList).getAllByRole("listitem")).toHaveLength(6);
      expect(within(visibleList).queryByText(/DASK/)).not.toBeInTheDocument();
      const found = within(visibleList).getByTitle(/Autodesk AutoCAD: Installation detected/);
      const missing = within(visibleList).getByTitle(/Microsoft Excel: Installation not detected/);
      expect(found).toHaveAttribute("title", expect.stringContaining("Connect=NOT_CONNECTED"));
      expect(missing).toHaveAttribute("title", expect.stringContaining("Install=NOT_INSTALLED"));
      expect(found.querySelector(".lucide-check")).toBeInTheDocument();
      expect(missing.querySelector("svg")).not.toBeInTheDocument();
      expect(within(visibleList).getByText("Blender").closest("li")?.querySelector(".lucide-check")).toBeInTheDocument();
    } finally {
      vi.useRealTimers();
    }
  });

  it("lets the user drag the integration row when reduced motion is enabled", () => {
    const preference = window.matchMedia("(prefers-reduced-motion: reduce)");
    const matchMedia = vi.spyOn(window, "matchMedia").mockReturnValue({ ...preference, matches: true });
    try {
      render(<IntegrationStrip integrations={null} t={getTranslations("en")} />);
      const strip = screen.getByRole("group", { name: "Integrations" });
      const setPointerCapture = vi.fn();
      Object.defineProperties(strip, {
        clientWidth: { value: 320 },
        scrollWidth: { value: 600 },
        setPointerCapture: { value: setPointerCapture },
      });
      const dragEvent = (type: string, clientX: number) => Object.assign(
        new MouseEvent(type, { bubbles: true, clientX }),
        { pointerId: 1, pointerType: "mouse" }
      );

      fireEvent(strip, dragEvent("pointerdown", 160));
      expect(setPointerCapture).toHaveBeenCalledWith(1);
      fireEvent(strip, dragEvent("pointermove", 80));
      expect(strip.scrollLeft).toBe(80);
      fireEvent(strip, dragEvent("pointermove", 130));
      expect(strip.scrollLeft).toBe(30);
      fireEvent(strip, dragEvent("lostpointercapture", 130));
      fireEvent(strip, dragEvent("pointermove", 100));
      expect(strip.scrollLeft).toBe(30);

      matchMedia.mockReturnValue({ ...preference, matches: false });
      fireEvent(strip, dragEvent("pointerdown", 160));
      fireEvent(strip, dragEvent("pointermove", 80));
      expect(strip.scrollLeft).toBe(30);
    } finally {
      matchMedia.mockRestore();
    }
  });

  it("scrolls the feed when dragged and caps long log previews", async () => {
    const api = createMockApi();
    const message = "Update check failed: a long diagnostic that continues beyond the window edge.";
    const longMessage = "X".repeat(239) + "🔎" + "Y".repeat(500);
    const log = {
      id: 1,
      timestamp: "2026-11-23T10:48:00Z",
      level: "INFO" as const,
      subsystem: "updater",
      message,
    };
    api.getServerLogs = async () => [log, { ...log, id: 2, message: longMessage }];
    render(<App api={api} />);
    const feed = screen.getByRole("region", { name: "Live Feed" });
    expect(await within(feed).findByText(message)).not.toHaveClass("truncate");
    expect(within(feed).getByTitle(longMessage)).toHaveTextContent("X".repeat(239) + "🔎…");
    expect(feed).toHaveClass("overflow-x-auto");
    Object.defineProperties(feed, {
      clientWidth: { value: 320 },
      scrollWidth: { value: 600 },
      setPointerCapture: { value: vi.fn() },
    });
    const dragEvent = (type: string, clientX: number) => Object.assign(
      new MouseEvent(type, { bubbles: true, clientX }),
      { pointerId: 1, pointerType: "mouse" }
    );
    fireEvent(feed, dragEvent("pointerdown", 160));
    fireEvent(feed, dragEvent("pointermove", 80));
    expect(feed.scrollLeft).toBe(80);
  });

  it("ends the scan if integration discovery fails", async () => {
    const api = createMockApi();
    api.getIntegrations = async () => {
      throw new Error("Detection failed");
    };
    vi.useFakeTimers();
    try {
      render(<App api={api} />);
      await act(async () => vi.advanceTimersByTimeAsync(2400));
      expect(screen.getByText("Integration scan failed.")).toBeVisible();
      expect(screen.getByText("2 Tools")).toBeVisible();
    } finally {
      vi.useRealTimers();
    }
  });

  it("shows update popup when available and allows declining via Later", async () => {
    const api = createMockApi({
      available: true,
      offline: false,
      latest_version: "0.2.0",
      notes: "New release notes",
    });
    render(<App api={api} />);

    await waitFor(() => {
      expect(screen.getByText("Update Available")).toBeInTheDocument();
    });
    expect(api.installUpdate).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "Later" }));
    expect(screen.queryByText("Update Available")).not.toBeInTheDocument();
    expect(api.installUpdate).not.toHaveBeenCalled();

    // App still operates normally after declining
    fireEvent.click(screen.getAllByRole("button", { name: "Start" })[0]);
    await waitFor(() => {
      expect(screen.getByText("Server Active")).toBeInTheDocument();
    });
  });

  it("suppresses update popup when offline", async () => {
    const api = createMockApi({ available: false, offline: true });
    render(<App api={api} />);

    await waitFor(() => {
      expect(screen.getByText("2 Tools")).toBeInTheDocument();
    });
    expect(screen.queryByText("Update Available")).not.toBeInTheDocument();
  });

  it("calls installUpdate when Update Now is clicked", async () => {
    const api = createMockApi({
      available: true,
      offline: false,
      latest_version: "0.2.0",
    });
    render(<App api={api} />);

    await waitFor(() => {
      expect(screen.getByText("Update Available")).toBeInTheDocument();
    });
    fireEvent.click(screen.getByRole("button", { name: "Update Now" }));
    await waitFor(() => {
      expect(api.installUpdate).toHaveBeenCalledTimes(1);
    });
  });

  it("filters tools in Tools screen and reveals required params on expand", async () => {
    const api = createMockApi();
    render(<App api={api} />);

    await waitFor(() => screen.getByRole("button", { name: "Tools" }));
    fireEvent.click(screen.getByRole("button", { name: "Tools" }));

    fireEvent.change(screen.getByLabelText("Search tools..."), {
      target: { value: "dxf" },
    });

    const rowBtn = await screen.findByText("cemp_dxf_inspect");
    fireEvent.click(rowBtn);
    expect(screen.getByText(/input_file/)).toBeInTheDocument();
  });

  it("requests direct Codex HTTP only after explicit confirmation", async () => {
    const api = createMockApi();
    const [agent] = await api.detectAgentClients();
    vi.mocked(api.detectAgentClients).mockResolvedValue([{
      ...agent, id: "openai_codex", name: "OpenAI Codex", configured: true,
      configured_transport: "streamable_http", status: "CONNECTED",
    }]);
    render(<App api={api} />);
    fireEvent.click(await screen.findByRole("button", { name: "Agents" }));
    fireEvent.click(await screen.findByRole("button", { name: "Use HTTP" }));
    expect(api.connectAgent).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Confirm & Connect" }));
    await waitFor(() => expect(api.connectAgent).toHaveBeenCalledWith(expect.objectContaining({
      client_id: "openai_codex", prefer_codex_http: true, overwrite_existing: true,
    })));
  });

  it("reveals the full Codex HTTP warning in a dismissible overlay", async () => {
    const api = createMockApi();
    const [agent] = await api.detectAgentClients();
    vi.mocked(api.detectAgentClients).mockResolvedValue([{
      ...agent, id: "openai_codex", name: "OpenAI Codex", configured: true,
      configured_transport: "streamable_http", status: "CONNECTED",
    }]);
    const warning = "No verified Codex HTTP session for this endpoint. Start a new Codex session and try Use HTTP again. STDIO remains enabled.";
    vi.mocked(api.connectAgent).mockRejectedValue(warning);

    render(<App api={api} />);
    fireEvent.click(await screen.findByRole("button", { name: "Agents" }));
    fireEvent.click(await screen.findByRole("button", { name: "Use HTTP" }));
    fireEvent.click(screen.getByRole("button", { name: "Confirm & Connect" }));

    const toggle = await screen.findByRole("button", { name: "Show warning details" });
    const details = document.getElementById(toggle.getAttribute("aria-controls")!);
    expect(toggle).toHaveAttribute("aria-expanded", "false");
    expect(details).not.toBeVisible();

    fireEvent.click(toggle);
    const collapse = screen.getByRole("button", { name: "Hide warning details" });
    expect(collapse).toHaveAttribute("aria-expanded", "true");
    expect(details).toBeVisible();
    expect(details).toHaveClass("absolute");
    expect(details).toHaveTextContent(warning);

    fireEvent.click(collapse);
    expect(details).not.toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "Show warning details" }));
    fireEvent.click(screen.getByRole("button", { name: "Dismiss warning" }));
    expect(toggle).not.toBeInTheDocument();
  });

  it("connects and disconnects agent with reassuring notice and shows MCP JSON", async () => {
    const api = createMockApi();
    render(<App api={api} />);

    await waitFor(() => screen.getByRole("button", { name: "Agents" }));
    fireEvent.click(screen.getByRole("button", { name: "Agents" }));

    expect(screen.getByText("MCP Configuration")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    expect(screen.getByText("Action Notice")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Confirm & Connect" }));

    await waitFor(() => {
      expect(screen.getByText("Reload Needed")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole("button", { name: "Disconnect" }));
    fireEvent.click(screen.getAllByRole("button", { name: "Disconnect" })[1]);

    await waitFor(() => {
      expect(screen.getByText("Standby")).toBeInTheDocument();
    });
  });

  it("supports TR/EN language switch and validates non-empty workspace path on Settings save", async () => {
    const api = createMockApi();
    render(<App api={api} />);

    await waitFor(() => screen.getByRole("button", { name: "Settings" }));
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));

    fireEvent.click(screen.getByRole("button", { name: "Türkçe" }));
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => {
      expect(screen.getByRole("heading", { name: "Ayarlar" })).toBeInTheDocument();
      expect(screen.getByText("Ana Ekran")).toBeInTheDocument();
      expect(screen.getByRole("button", { name: /^(Kaydet|Kaydedildi)$/ })).toBeEnabled();
    });

    fireEvent.change(screen.getByLabelText("Çalışma Klasörü"), {
      target: { value: "" },
    });
    fireEvent.click(screen.getByRole("button", { name: /^(Kaydet|Kaydedildi)$/ }));

    expect(
      screen.getByText("Çalışma klasörü boş olamaz.")
    ).toBeInTheDocument();
  });

  it("warns about unsaved Settings changes when leaving and supports save/discard/stay", async () => {
    const api = createMockApi();
    render(<App api={api} />);

    await waitFor(() => screen.getByRole("button", { name: "Settings" }));
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));

    // No changes yet: leaving is immediate, no popup.
    fireEvent.click(screen.getByRole("button", { name: "Tools" }));
    expect(screen.queryByText("You have unsaved changes")).not.toBeInTheDocument();

    // Make an unsaved language change and try to leave.
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    fireEvent.click(screen.getByRole("button", { name: "Türkçe" }));
    fireEvent.click(screen.getByRole("button", { name: "Tools" }));
    expect(screen.getByText("You have unsaved changes")).toBeInTheDocument();

    // Stay keeps Settings open with the draft intact.
    fireEvent.click(screen.getByRole("button", { name: "Stay in Settings" }));
    expect(screen.queryByText("You have unsaved changes")).not.toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Settings" })).toBeInTheDocument();

    // Save & Leave persists Turkish and navigates away.
    fireEvent.click(screen.getByRole("button", { name: "Tools" }));
    fireEvent.click(screen.getByRole("button", { name: "Save & Leave" }));
    await waitFor(() => {
      expect(api.updateSettings).toHaveBeenCalledTimes(1);
      expect(screen.getByRole("heading", { name: "Araçlar" })).toBeInTheDocument();
    });

    // Discard & Leave drops changes.
    fireEvent.click(screen.getByRole("button", { name: "Ayarlar" }));
    fireEvent.click(screen.getByRole("button", { name: "English" }));
    fireEvent.click(screen.getByRole("button", { name: "Ana Ekran" }));
    fireEvent.click(screen.getByRole("button", { name: "Vazgeç ve Çık" }));
    await waitFor(() => {
      expect(screen.getByText("Sunucu Durduruldu")).toBeInTheDocument();
    });
    expect(api.updateSettings).toHaveBeenCalledTimes(1);
  });

  it("allows browsing/editing agent config path via 3-dot picker and shows example path", async () => {
    const api = createMockApi();
    (api.pickAgentConfigFile as ReturnType<typeof vi.fn>).mockResolvedValueOnce(
      "D:\\CustomAgents\\antigravity\\mcp_config.json"
    );
    render(<App api={api} />);

    await waitFor(() => screen.getByRole("button", { name: "Agents" }));
    fireEvent.click(screen.getByRole("button", { name: "Agents" }));

    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    expect(screen.getByText(/Example path:/)).toBeInTheDocument();

    const browseBtn = screen.getByRole("button", { name: "Browse config file" });
    fireEvent.click(browseBtn);

    await waitFor(() => {
      expect(
        (screen.getByLabelText("Target File") as HTMLInputElement).value
      ).toBe("D:\\CustomAgents\\antigravity\\mcp_config.json");
    });

    fireEvent.click(screen.getByRole("button", { name: "Confirm & Connect" }));
    await waitFor(() => {
      expect(api.connectAgent).toHaveBeenCalledWith(
        expect.objectContaining({
          client_id: "antigravity",
          config_path_override: "D:\\CustomAgents\\antigravity\\mcp_config.json",
        })
      );
    });
  });

  it("supports scoped agent refresh and per-card Reload action with status reason", async () => {
    const api = createMockApi();
    render(<App api={api} />);

    await waitFor(() => screen.getByRole("button", { name: "Agents" }));
    fireEvent.click(screen.getByRole("button", { name: "Agents" }));

    // Toggle to Workspace scope -> triggers scoped detection
    fireEvent.click(screen.getByRole("button", { name: "Workspace" }));
    await waitFor(() => {
      expect(api.detectAgentClientsForScope).toHaveBeenCalledWith("workspace");
    });

    // Connect agent -> Reload button becomes visible on the configured card
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    fireEvent.click(screen.getByRole("button", { name: "Confirm & Connect" }));
    await waitFor(() => {
      expect(
        screen.getByRole("button", { name: /Reload Google Antigravity/i })
      ).toBeInTheDocument();
    });

    fireEvent.click(
      screen.getByRole("button", { name: /Reload Google Antigravity/i })
    );
    await waitFor(() => {
      expect(api.reloadAgentStatus).toHaveBeenCalledWith(
        "antigravity",
        "workspace"
      );
      expect(screen.getByText("Refreshed")).toBeInTheDocument();
    });
  });

  it("distinguishes inaccessible private update feed from up-to-date in Settings", async () => {
    const api = createMockApi({
      available: false,
      offline: true,
      feed_status: "auth_required",
      feed_detail: "HTTP 401 Unauthorized",
    });
    render(<App api={api} />);

    await waitFor(() => screen.getByRole("button", { name: "Settings" }));
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    fireEvent.click(screen.getByRole("button", { name: "Updates" }));

    await waitFor(() => {
      expect(
        screen.getByText(/Update feed inaccessible/i)
      ).toBeInTheDocument();
    });
  });

  it("generates and copies a redacted local support summary from Settings", async () => {
    const writeText = vi.fn(async () => {});
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText },
      configurable: true,
    });

    const api = createMockApi();
    render(<App api={api} />);

    await waitFor(() => screen.getByRole("button", { name: "Settings" }));
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    fireEvent.click(
      screen.getByRole("button", { name: /Copy Support Summary/i })
    );

    await waitFor(() => {
      expect(api.getSupportSummary).toHaveBeenCalledTimes(1);
      expect(writeText).toHaveBeenCalledWith(
        expect.stringContaining("<USERPROFILE>")
      );
      expect(
        screen.getByLabelText("Redacted support summary")
      ).toBeInTheDocument();
    });
  });

  it("shows session total tool calls and per-tool breakdown modal on Home when server is running", async () => {
    const api = createMockApi();
    (api.startServer as ReturnType<typeof vi.fn>).mockImplementationOnce(async () => ({
      state: "RUNNING",
      transport: "streamable_http",
      endpoint: "http://127.0.0.1:43120/mcp",
      health_url: "http://127.0.0.1:43120/health",
      pid: 4242,
      cemp_version: "0.1.0",
      binary_path: null,
      binary_source: "test",
      workspace_path: "C:\\tmp\\cemp-ws",
      active_profiles: ["core"],
      uptime_seconds: 10,
      started_at: null,
      last_message: "Verified MCP handshake",
      last_error: null,
      connected_sessions: 1,
      total_tool_calls: 5,
      tool_call_counts: [
        { tool_name: "cemp_system_info", count: 3 },
        { tool_name: "cemp_project_init", count: 2 },
      ],
      stdio_tool_call_counts: [{ tool_name: "cemp_system_info", count: 1 }],
      verified_tool_count: 2,
      protocol_version: "2025-03-26",
    }));

    render(<App api={api} />);

    // The HTTP counter has no value while the server is stopped.
    await waitFor(() => {
      expect(screen.getByTestId("home-total-tool-calls")).toHaveTextContent("-");
    });
    fireEvent.click(screen.getAllByRole("button", { name: "Start" })[0]);
    await waitFor(() => {
      expect(screen.getByTestId("home-total-tool-calls")).toHaveTextContent("5");
    });
    expect(screen.getByTestId("home-stdio-tool-calls")).toHaveTextContent("1");

    fireEvent.click(screen.getByRole("button", { name: "Details" }));
    const dialog = await screen.findByRole("dialog", { name: "Session Tool Calls" });
    expect(dialog).toHaveTextContent("cemp_system_info");
    expect(dialog).toHaveTextContent("3");
    expect(dialog).toHaveTextContent("cemp_project_init");
    expect(dialog).toHaveTextContent("2");
    fireEvent.click(within(dialog).getByRole("button", { name: "STDIO" }));
    expect(dialog).toHaveTextContent("cemp_system_info");
    expect(dialog).not.toHaveTextContent("cemp_project_init");

    fireEvent.click(screen.getAllByRole("button", { name: "Close" })[0]);
    await waitFor(() => {
      expect(
        screen.queryByRole("dialog", { name: "Session Tool Calls" })
      ).not.toBeInTheDocument();
    });
  });

  it("refreshes STDIO counts while the HTTP server is stopped", async () => {
    const api = createMockApi();
    const stopped = await api.getServerStatus();
    render(<App api={api} />);
    await waitFor(() => expect(screen.getByTestId("home-stdio-tool-calls")).toHaveTextContent("0"));
    vi.mocked(api.getServerStatus).mockResolvedValue({
      ...stopped,
      stdio_tool_call_counts: [{ tool_name: "cemp_system_info", count: 1 }],
    });
    await waitFor(
      () => expect(screen.getByTestId("home-stdio-tool-calls")).toHaveTextContent("1"),
      { timeout: 3500 }
    );
    expect(screen.getByTestId("home-total-tool-calls")).toHaveTextContent("-");
    fireEvent.click(screen.getByRole("button", { name: "Details" }));
    const dialog = screen.getByRole("dialog", { name: "Session Tool Calls" });
    expect(within(dialog).getByRole("button", { name: "STDIO" })).toHaveAttribute("aria-pressed", "true");
    expect(dialog).toHaveTextContent("cemp_system_info");
  });
});

it("reveals the packaged Blender add-on from Settings", async () => {
  const api = createMockApi();
  const info = await api.getAppInfo();
  api.getAppInfo = vi.fn(async () => ({ ...info, blender_addon_bundled: true }));
  render(<App api={api} />);

  fireEvent.click(screen.getByRole("button", { name: "Settings" }));
  fireEvent.click(await screen.findByRole("button", { name: "Show Blender add-on" }));
  expect(api.revealBlenderAddon).toHaveBeenCalledOnce();
});
