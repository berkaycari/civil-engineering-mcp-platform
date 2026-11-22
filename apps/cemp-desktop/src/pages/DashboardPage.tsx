import React from "react";
import {
  Play,
  Square,
  RotateCw,
  PlugZap,
  ArrowRight,
  FolderOpen,
  Cpu,
  Layers,
  Wrench,
  CheckCircle2,
  AlertTriangle,
} from "lucide-react";
import type {
  AgentClientInfo,
  DesktopSettings,
  NavSection,
  PlatformIntegrationsReport,
  ProfileOptionInfo,
  ServerStatusSnapshot,
  ToolCatalogResponse,
} from "../types/cemp";
import {
  agentStatusTone,
  integrationStatusTone,
  serverStateTone,
  StatusBadge,
} from "../components/StatusBadge";

interface DashboardPageProps {
  serverStatus: ServerStatusSnapshot | null;
  settings: DesktopSettings | null;
  catalog: ToolCatalogResponse | null;
  integrations: PlatformIntegrationsReport | null;
  profiles: ProfileOptionInfo[];
  agents: AgentClientInfo[];
  busyAction: string | null;
  onStartServer: () => void;
  onStopServer: () => void;
  onRestartServer: () => void;
  onNavigate: (section: NavSection, integrationId?: string) => void;
  onQuickConnectAntigravity: () => void;
}

function formatUptime(secs: number | null | undefined): string {
  if (secs === null || secs === undefined) return "—";
  const h = Math.floor(secs / 3600);
  const m = Math.floor((secs % 3600) / 60);
  const s = secs % 60;
  if (h > 0) return `${h}h ${m}m ${s}s`;
  if (m > 0) return `${m}m ${s}s`;
  return `${s}s`;
}

export const DashboardPage: React.FC<DashboardPageProps> = ({
  serverStatus,
  settings,
  catalog,
  integrations,
  profiles,
  agents,
  busyAction,
  onStartServer,
  onStopServer,
  onRestartServer,
  onNavigate,
  onQuickConnectAntigravity,
}) => {
  const state = serverStatus?.state ?? "STOPPED";
  const isRunning = state === "RUNNING";
  const isTransitioning = state === "STARTING" || state === "STOPPING";
  const antigravity = agents.find((a) => a.id === "antigravity");

  const stats = [
    {
      label: "Registered MCP Tools",
      value: catalog ? String(catalog.snapshot.total_tools) : "—",
      sub: catalog
        ? `${catalog.snapshot.total_operations} sub-operations (${catalog.mode})`
        : "Loading registry",
      icon: Wrench,
    },
    {
      label: "Available Profiles",
      value: String(profiles.length || 8),
      sub: `${serverStatus?.active_profiles.length ?? settings?.profiles.length ?? 0} active in session`,
      icon: Layers,
    },
    {
      label: "Registered Integrations",
      value: integrations ? String(integrations.total_integrations) : "—",
      sub: integrations
        ? `${integrations.detected_applications_count} app(s) detected on ${integrations.os}`
        : "Scanning host",
      icon: Cpu,
    },
    {
      label: "Available Workers",
      value: integrations ? String(integrations.available_workers_count) : "—",
      sub: integrations
        ? `CEMP v${integrations.cemp_version}`
        : "Checking workers",
      icon: CheckCircle2,
    },
  ];

  return (
    <div className="space-y-5">
      {/* Top Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-lg font-bold tracking-tight">Dashboard</h1>
          <p className="text-xs" style={{ color: "var(--cemp-text-muted)" }}>
            Managed CEMP MCP server lifecycle, host readiness, and AI agent connectivity.
          </p>
        </div>
        {antigravity && (
          <div className="flex items-center gap-2">
            <StatusBadge
              label={`Antigravity: ${antigravity.status}`}
              tone={agentStatusTone(antigravity.status)}
            />
            <button
              type="button"
              onClick={onQuickConnectAntigravity}
              className="inline-flex items-center gap-1.5 rounded px-3 py-1.5 text-xs font-semibold transition-opacity hover:opacity-90"
              style={{
                backgroundColor: "var(--cemp-accent)",
                color: "var(--cemp-accent-fg)",
              }}
            >
              <PlugZap className="h-3.5 w-3.5" />
              Connect to Antigravity
            </button>
          </div>
        )}
      </div>

      {/* Server Control Panel */}
      <section
        className="rounded-md border p-4 space-y-4"
        style={{
          backgroundColor: "var(--cemp-surface)",
          borderColor: "var(--cemp-border)",
        }}
      >
        <div className="flex flex-wrap items-center justify-between gap-3 pb-3 border-b" style={{ borderColor: "var(--cemp-border)" }}>
          <div className="flex items-center gap-3">
            <h2 className="text-sm font-semibold">MCP Server Control</h2>
            <StatusBadge label={state} tone={serverStateTone(state)} dot />
            {serverStatus?.verified_tool_count !== null &&
              serverStatus?.verified_tool_count !== undefined && (
                <span
                  className="text-xs font-medium"
                  style={{ color: "var(--cemp-text-muted)" }}
                >
                  {serverStatus.verified_tool_count} live tools verified
                </span>
              )}
          </div>

          <div className="flex items-center gap-2">
            <button
              type="button"
              disabled={isRunning || isTransitioning || busyAction !== null}
              onClick={onStartServer}
              className="inline-flex items-center gap-1.5 rounded px-3 py-1.5 text-xs font-semibold disabled:opacity-45 transition-opacity"
              style={{
                backgroundColor: "var(--cemp-accent)",
                color: "var(--cemp-accent-fg)",
              }}
            >
              <Play className="h-3.5 w-3.5" />
              {busyAction === "start" ? "Starting..." : "Start Server"}
            </button>
            <button
              type="button"
              disabled={(!isRunning && state !== "FAILED") || isTransitioning || busyAction !== null}
              onClick={onStopServer}
              className="inline-flex items-center gap-1.5 rounded border px-3 py-1.5 text-xs font-semibold disabled:opacity-45"
              style={{
                borderColor: "var(--cemp-border-strong)",
                color: "var(--cemp-text)",
              }}
            >
              <Square className="h-3.5 w-3.5" />
              {busyAction === "stop" ? "Stopping..." : "Stop Server"}
            </button>
            <button
              type="button"
              disabled={isTransitioning || busyAction !== null}
              onClick={onRestartServer}
              className="inline-flex items-center gap-1.5 rounded border px-3 py-1.5 text-xs font-semibold disabled:opacity-45"
              style={{
                borderColor: "var(--cemp-border-strong)",
                color: "var(--cemp-text-secondary)",
              }}
            >
              <RotateCw className="h-3.5 w-3.5" />
              Restart
            </button>
          </div>
        </div>

        {/* Telemetry Grid */}
        <div className="grid grid-cols-2 md:grid-cols-4 gap-3 text-xs">
          <div className="space-y-0.5">
            <div style={{ color: "var(--cemp-text-muted)" }}>Transport</div>
            <div className="font-mono-code font-medium">
              {serverStatus?.transport ?? "streamable_http"}
            </div>
          </div>
          <div className="space-y-0.5">
            <div style={{ color: "var(--cemp-text-muted)" }}>Endpoint</div>
            <div className="font-mono-code font-medium truncate" title={serverStatus?.endpoint ?? ""}>
              {serverStatus?.endpoint ?? "Not listening"}
            </div>
          </div>
          <div className="space-y-0.5">
            <div style={{ color: "var(--cemp-text-muted)" }}>Process ID</div>
            <div className="font-mono-code font-medium">
              {serverStatus?.pid ?? "—"}
            </div>
          </div>
          <div className="space-y-0.5">
            <div style={{ color: "var(--cemp-text-muted)" }}>CEMP Version / Uptime</div>
            <div className="font-mono-code font-medium">
              v{serverStatus?.cemp_version ?? "0.1.0"} · {formatUptime(serverStatus?.uptime_seconds)}
            </div>
          </div>
          <div className="space-y-0.5 col-span-2">
            <div style={{ color: "var(--cemp-text-muted)" }}>Selected Workspace</div>
            <div
              className="font-mono-code truncate flex items-center gap-1"
              title={serverStatus?.workspace_path ?? settings?.workspace_path}
            >
              <FolderOpen className="h-3.5 w-3.5 shrink-0" style={{ color: "var(--cemp-text-muted)" }} />
              {serverStatus?.workspace_path ?? settings?.workspace_path ?? "—"}
            </div>
          </div>
          <div className="space-y-0.5">
            <div style={{ color: "var(--cemp-text-muted)" }}>Active Profiles</div>
            <div className="font-mono-code truncate">
              {(serverStatus?.active_profiles ?? settings?.profiles ?? []).join(", ") || "core"}
            </div>
          </div>
          <div className="space-y-0.5">
            <div style={{ color: "var(--cemp-text-muted)" }}>Connected Sessions</div>
            <div className="font-mono-code font-medium">
              {serverStatus?.connected_sessions ?? 0} active MCP client(s)
            </div>
          </div>
        </div>

        {(serverStatus?.last_error || serverStatus?.last_message) && (
          <div
            className="flex items-start gap-2 rounded border px-3 py-2 text-xs"
            style={{
              backgroundColor: serverStatus.last_error
                ? "var(--cemp-danger-bg)"
                : "var(--cemp-surface-muted)",
              borderColor: serverStatus.last_error
                ? "var(--cemp-danger)"
                : "var(--cemp-border)",
              color: serverStatus.last_error
                ? "var(--cemp-danger)"
                : "var(--cemp-text-secondary)",
            }}
          >
            {serverStatus.last_error && (
              <AlertTriangle className="h-4 w-4 shrink-0 mt-0.5" />
            )}
            <span className="break-all">
              {serverStatus.last_error ?? serverStatus.last_message}
            </span>
          </div>
        )}
      </section>

      {/* Compact Statistics Row */}
      <section className="grid grid-cols-2 lg:grid-cols-4 gap-3">
        {stats.map((item) => {
          const Icon = item.icon;
          return (
            <div
              key={item.label}
              className="rounded-md border px-3.5 py-3 space-y-1"
              style={{
                backgroundColor: "var(--cemp-surface)",
                borderColor: "var(--cemp-border)",
              }}
            >
              <div className="flex items-center justify-between">
                <span
                  className="text-[11px] font-medium uppercase tracking-wider"
                  style={{ color: "var(--cemp-text-muted)" }}
                >
                  {item.label}
                </span>
                <Icon className="h-3.5 w-3.5" style={{ color: "var(--cemp-accent)" }} />
              </div>
              <div className="text-xl font-bold tracking-tight">{item.value}</div>
              <div className="text-[11px] truncate" style={{ color: "var(--cemp-text-muted)" }}>
                {item.sub}
              </div>
            </div>
          );
        })}
      </section>

      {/* Engineering Integrations Overview */}
      <section className="space-y-2.5">
        <div className="flex items-center justify-between">
          <h2 className="text-sm font-semibold">Engineering Integrations Overview</h2>
          <button
            type="button"
            onClick={() => onNavigate("integrations")}
            className="inline-flex items-center gap-1 text-xs font-medium hover:underline"
            style={{ color: "var(--cemp-accent)" }}
          >
            Full inventory & AI agents
            <ArrowRight className="h-3.5 w-3.5" />
          </button>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-4 gap-3">
          {(integrations?.integrations ?? []).map((item) => (
            <button
              key={item.id}
              type="button"
              onClick={() => onNavigate("integrations", item.id)}
              className="text-left rounded-md border p-3 space-y-2 transition-colors hover:opacity-95"
              style={{
                backgroundColor: "var(--cemp-surface)",
                borderColor: "var(--cemp-border)",
              }}
            >
              <div className="flex items-start justify-between gap-2">
                <div>
                  <div className="text-xs font-semibold">{item.name}</div>
                  <div
                    className="text-[11px]"
                    style={{ color: "var(--cemp-text-muted)" }}
                  >
                    {item.category} · {item.related_tool_count} tools
                  </div>
                </div>
                <StatusBadge
                  label={item.status_code}
                  tone={integrationStatusTone(item.status_code)}
                />
              </div>
              <div className="grid grid-cols-3 gap-1 text-[10.5px] pt-1 border-t" style={{ borderColor: "var(--cemp-border)", color: "var(--cemp-text-secondary)" }}>
                <span>App: {item.installed_on_machine ? "Yes" : "No"}</span>
                <span>Worker: {item.worker_available ? "Yes" : "No"}</span>
                <span>Live: {item.connected_and_operational ? "Ready" : "Idle"}</span>
              </div>
            </button>
          ))}
        </div>
      </section>
    </div>
  );
};
