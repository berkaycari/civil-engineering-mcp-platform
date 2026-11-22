import React, { useState } from "react";
import {
  CheckCircle2,
  PlugZap,
  RefreshCw,
  RotateCcw,
  ShieldCheck,
  Unplug,
  XCircle,
} from "lucide-react";
import type {
  AgentClientId,
  AgentClientInfo,
  AgentScope,
  DesktopSettings,
  PlatformIntegrationsReport,
} from "../types/cemp";
import {
  agentStatusTone,
  integrationStatusTone,
  StatusBadge,
} from "../components/StatusBadge";

interface IntegrationsPageProps {
  integrations: PlatformIntegrationsReport | null;
  agents: AgentClientInfo[];
  settings: DesktopSettings | null;
  selectedIntegrationId: string | null;
  busyAgentAction: string | null;
  onSelectIntegration: (id: string) => void;
  onRefresh: () => void;
  onRequestConnectAgent: (
    client: AgentClientInfo,
    scope: AgentScope,
    overwriteExisting: boolean
  ) => void;
  onRequestDisconnectAgent: (client: AgentClientInfo, scope: AgentScope) => void;
  onRestoreBackup: (backupId: string, scope: AgentScope) => void;
}

export const IntegrationsPage: React.FC<IntegrationsPageProps> = ({
  integrations,
  agents,
  settings,
  selectedIntegrationId,
  busyAgentAction,
  onSelectIntegration,
  onRefresh,
  onRequestConnectAgent,
  onRequestDisconnectAgent,
  onRestoreBackup,
}) => {
  const [agentScopeMap, setAgentScopeMap] = useState<Record<string, AgentScope>>({});

  const getScope = (client: AgentClientInfo): AgentScope =>
    agentScopeMap[client.id] ?? settings?.default_agent_scope ?? client.active_scope;

  const setScope = (id: AgentClientId, scope: AgentScope) =>
    setAgentScopeMap((prev) => ({ ...prev, [id]: scope }));

  const appItems = integrations?.integrations ?? [];
  const selectedApp =
    appItems.find((i) => i.id === selectedIntegrationId) ?? appItems[0] ?? null;

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-lg font-bold tracking-tight">Integrations</h1>
          <p className="text-xs" style={{ color: "var(--cemp-text-muted)" }}>
            One-click AI agent MCP configuration and engineering application / worker inventory.
          </p>
        </div>
        <button
          type="button"
          onClick={onRefresh}
          className="inline-flex items-center gap-1.5 rounded border px-3 py-1.5 text-xs font-medium hover:opacity-80"
          style={{
            borderColor: "var(--cemp-border-strong)",
            color: "var(--cemp-text-secondary)",
          }}
        >
          <RefreshCw className="h-3.5 w-3.5" />
          Re-scan Host
        </button>
      </div>

      {/* Section 1: One-Click AI Agent Connections */}
      <section className="space-y-3">
        <div className="flex items-center justify-between">
          <h2 className="text-sm font-semibold">AI Agent Integrations (One-Click Setup)</h2>
          <span className="text-[11px]" style={{ color: "var(--cemp-text-muted)" }}>
            Atomic backups & unrelated server entries preserved
          </span>
        </div>

        <div className="grid grid-cols-1 lg:grid-cols-2 gap-3">
          {agents.map((client) => {
            const scope = client.supports_workspace ? getScope(client) : "global";
            const busy = busyAgentAction === client.id;
            const targetPath =
              scope === "workspace"
                ? client.workspace_config_path
                : client.global_config_path;

            return (
              <div
                key={client.id}
                className="rounded-md border p-4 space-y-3"
                style={{
                  backgroundColor: "var(--cemp-surface)",
                  borderColor:
                    client.id === "antigravity"
                      ? "color-mix(in srgb, var(--cemp-accent) 45%, var(--cemp-border))"
                      : "var(--cemp-border)",
                }}
              >
                <div className="flex items-start justify-between gap-2">
                  <div>
                    <div className="flex items-center gap-2">
                      <h3 className="text-sm font-semibold">{client.name}</h3>
                      {client.id === "antigravity" && (
                        <span
                          className="rounded px-1.5 py-0.5 text-[10px] font-semibold uppercase"
                          style={{
                            backgroundColor: "var(--cemp-accent-soft)",
                            color: "var(--cemp-accent)",
                          }}
                        >
                          Primary
                        </span>
                      )}
                    </div>
                    <div
                      className="text-[11px] mt-0.5"
                      style={{ color: "var(--cemp-text-muted)" }}
                    >
                      {client.installed
                        ? `Detected: ${client.install_path ?? "installed"}`
                        : "Not installed on this machine"}{" "}
                      · Preferred: {client.preferred_transport}
                    </div>
                  </div>
                  <StatusBadge
                    label={client.status}
                    tone={agentStatusTone(client.status)}
                    dot
                  />
                </div>

                {/* Scope Selector */}
                <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                  <div className="flex items-center gap-1.5">
                    <span style={{ color: "var(--cemp-text-muted)" }}>Scope:</span>
                    <button
                      type="button"
                      disabled={!client.supports_global}
                      onClick={() => setScope(client.id, "global")}
                      className="rounded border px-2 py-0.5 text-[11px] font-medium"
                      style={{
                        borderColor:
                          scope === "global"
                            ? "var(--cemp-accent)"
                            : "var(--cemp-border)",
                        backgroundColor:
                          scope === "global"
                            ? "var(--cemp-accent-soft)"
                            : "transparent",
                      }}
                    >
                      Global
                    </button>
                    {client.supports_workspace && (
                      <button
                        type="button"
                        onClick={() => setScope(client.id, "workspace")}
                        className="rounded border px-2 py-0.5 text-[11px] font-medium"
                        style={{
                          borderColor:
                            scope === "workspace"
                              ? "var(--cemp-accent)"
                              : "var(--cemp-border)",
                          backgroundColor:
                            scope === "workspace"
                              ? "var(--cemp-accent-soft)"
                              : "transparent",
                        }}
                      >
                        Workspace
                      </button>
                    )}
                  </div>
                  <span
                    className="text-[11px]"
                    style={{ color: "var(--cemp-text-muted)" }}
                  >
                    {client.unrelated_server_count} unrelated MCP entry(ies)
                  </span>
                </div>

                <div
                  className="font-mono-code truncate rounded border px-2.5 py-1.5 text-[11px]"
                  style={{
                    backgroundColor: "var(--cemp-surface-muted)",
                    borderColor: "var(--cemp-border)",
                    color: "var(--cemp-text-secondary)",
                  }}
                  title={targetPath ?? ""}
                >
                  {targetPath ?? "Configuration path unavailable"}
                </div>

                <p
                  className="text-xs leading-relaxed"
                  style={{ color: "var(--cemp-text-secondary)" }}
                >
                  {client.status_detail}
                </p>

                {client.configured && (
                  <div
                    className="rounded border px-2.5 py-1.5 text-[11px]"
                    style={{
                      backgroundColor: "var(--cemp-info-bg)",
                      borderColor: "color-mix(in srgb, var(--cemp-info) 30%, transparent)",
                      color: "var(--cemp-text-secondary)",
                    }}
                  >
                    <strong>Reload Guidance:</strong> {client.reload_guidance}
                  </div>
                )}

                <div className="flex flex-wrap items-center gap-2 pt-1">
                  <button
                    type="button"
                    disabled={!client.supported_on_os || busy}
                    onClick={() =>
                      onRequestConnectAgent(client, scope, client.configured)
                    }
                    className="inline-flex items-center gap-1.5 rounded px-3 py-1.5 text-xs font-semibold disabled:opacity-45"
                    style={{
                      backgroundColor: "var(--cemp-accent)",
                      color: "var(--cemp-accent-fg)",
                    }}
                  >
                    <PlugZap className="h-3.5 w-3.5" />
                    {busy
                      ? "Applying..."
                      : client.configured
                      ? "Update / Repair Connection"
                      : "Connect to Agent"}
                  </button>

                  {client.configured && (
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => onRequestDisconnectAgent(client, scope)}
                      className="inline-flex items-center gap-1.5 rounded border px-3 py-1.5 text-xs font-medium disabled:opacity-45"
                      style={{
                        borderColor: "var(--cemp-border-strong)",
                        color: "var(--cemp-danger)",
                      }}
                    >
                      <Unplug className="h-3.5 w-3.5" />
                      Disconnect
                    </button>
                  )}

                  {client.latest_backup && (
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() =>
                        onRestoreBackup(client.latest_backup!.backup_id, scope)
                      }
                      className="inline-flex items-center gap-1 rounded border px-2.5 py-1.5 text-[11px] font-medium hover:opacity-80"
                      style={{
                        borderColor: "var(--cemp-border)",
                        color: "var(--cemp-text-secondary)",
                      }}
                    >
                      <RotateCcw className="h-3 w-3" />
                      Restore Backup
                    </button>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      </section>

      {/* Section 2: Engineering Applications & Workers */}
      <section className="space-y-3">
        <div className="flex items-center justify-between">
          <h2 className="text-sm font-semibold">
            Engineering Applications & Worker Runtimes
          </h2>
          {integrations && (
            <span className="text-[11px]" style={{ color: "var(--cemp-text-muted)" }}>
              Host: {integrations.os}/{integrations.arch} · .NET Runtime:{" "}
              {integrations.dotnet_runtime_installed ? "Yes" : "No"} · Python:{" "}
              {integrations.python_version ?? (integrations.python_runtime_available ? "Available" : "No")}
            </span>
          )}
        </div>

        <div className="grid grid-cols-1 lg:grid-cols-12 gap-4">
          {/* Inventory Table */}
          <div
            className="lg:col-span-7 overflow-hidden rounded-md border"
            style={{
              backgroundColor: "var(--cemp-surface)",
              borderColor: "var(--cemp-border)",
            }}
          >
            <table className="w-full text-left text-xs">
              <thead
                style={{
                  backgroundColor: "var(--cemp-surface-muted)",
                  color: "var(--cemp-text-muted)",
                }}
              >
                <tr>
                  <th className="px-3 py-2 font-semibold">Integration</th>
                  <th className="px-3 py-2 font-semibold">OS</th>
                  <th className="px-3 py-2 font-semibold">App</th>
                  <th className="px-3 py-2 font-semibold">Worker</th>
                  <th className="px-3 py-2 font-semibold">Tools</th>
                  <th className="px-3 py-2 font-semibold">Status</th>
                </tr>
              </thead>
              <tbody>
                {appItems.map((item) => {
                  const selected = selectedApp?.id === item.id;
                  return (
                    <tr
                      key={item.id}
                      onClick={() => onSelectIntegration(item.id)}
                      className="cursor-pointer border-t transition-colors"
                      style={{
                        borderColor: "var(--cemp-border)",
                        backgroundColor: selected
                          ? "var(--cemp-accent-soft)"
                          : "transparent",
                      }}
                    >
                      <td className="px-3 py-2">
                        <div className="font-semibold">{item.name}</div>
                        <div
                          className="text-[11px]"
                          style={{ color: "var(--cemp-text-muted)" }}
                        >
                          {item.category}
                        </div>
                      </td>
                      <td className="px-3 py-2">
                        {item.os_supported ? "Supported" : "Unsupported"}
                      </td>
                      <td className="px-3 py-2">
                        {item.installed_on_machine ? (
                          <CheckCircle2
                            className="h-4 w-4"
                            style={{ color: "var(--cemp-success)" }}
                          />
                        ) : (
                          <XCircle
                            className="h-4 w-4"
                            style={{ color: "var(--cemp-text-muted)" }}
                          />
                        )}
                      </td>
                      <td className="px-3 py-2">
                        {item.worker_available ? "Available" : "Missing"}
                      </td>
                      <td className="px-3 py-2 font-mono-code">
                        {item.related_tool_count}
                      </td>
                      <td className="px-3 py-2">
                        <StatusBadge
                          label={item.status_code}
                          tone={integrationStatusTone(item.status_code)}
                        />
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>

          {/* Selected Integration Detail */}
          <div
            className="lg:col-span-5 rounded-md border p-4 space-y-3"
            style={{
              backgroundColor: "var(--cemp-surface)",
              borderColor: "var(--cemp-border)",
            }}
          >
            {!selectedApp ? (
              <div
                className="text-xs"
                style={{ color: "var(--cemp-text-muted)" }}
              >
                Select an engineering integration to inspect details.
              </div>
            ) : (
              <>
                <div className="flex items-start justify-between gap-2 pb-2 border-b" style={{ borderColor: "var(--cemp-border)" }}>
                  <div>
                    <h3 className="text-sm font-bold">{selectedApp.name}</h3>
                    <div
                      className="font-mono-code text-[11px]"
                      style={{ color: "var(--cemp-text-muted)" }}
                    >
                      id: {selectedApp.id} · profile: {selectedApp.profile}
                    </div>
                  </div>
                  <StatusBadge
                    label={selectedApp.status_code}
                    tone={integrationStatusTone(selectedApp.status_code)}
                  />
                </div>

                <p
                  className="text-xs leading-relaxed"
                  style={{ color: "var(--cemp-text-secondary)" }}
                >
                  {selectedApp.explanation}
                </p>

                <div className="space-y-1.5 text-xs">
                  <div className="flex justify-between">
                    <span style={{ color: "var(--cemp-text-muted)" }}>CEMP Supported</span>
                    <span className="font-medium">{selectedApp.cemp_supported ? "Yes" : "No"}</span>
                  </div>
                  <div className="flex justify-between">
                    <span style={{ color: "var(--cemp-text-muted)" }}>Supported OS</span>
                    <span className="font-mono-code">{selectedApp.supported_oses.join(", ")}</span>
                  </div>
                  <div className="flex justify-between">
                    <span style={{ color: "var(--cemp-text-muted)" }}>Application Installed</span>
                    <span className="font-medium">
                      {selectedApp.installed_on_machine
                        ? selectedApp.detected_version ?? "Installed"
                        : "Not detected"}
                    </span>
                  </div>
                  <div className="flex justify-between">
                    <span style={{ color: "var(--cemp-text-muted)" }}>Worker Available</span>
                    <span className="font-medium">
                      {selectedApp.worker_available ? "Yes" : "No"}
                    </span>
                  </div>
                  <div className="flex justify-between">
                    <span style={{ color: "var(--cemp-text-muted)" }}>Runtime</span>
                    <span className="font-medium">{selectedApp.runtime_details}</span>
                  </div>
                  <div className="flex justify-between">
                    <span style={{ color: "var(--cemp-text-muted)" }}>Connected & Operational</span>
                    <span className="font-medium">
                      {selectedApp.connected_and_operational ? "Operational" : "Not connected"}
                    </span>
                  </div>
                </div>

                {selectedApp.detected_path && (
                  <div className="space-y-1 text-xs">
                    <div style={{ color: "var(--cemp-text-muted)" }}>Detected Executable</div>
                    <div
                      className="font-mono-code break-all rounded border px-2 py-1 text-[11px]"
                      style={{
                        backgroundColor: "var(--cemp-surface-muted)",
                        borderColor: "var(--cemp-border)",
                      }}
                    >
                      {selectedApp.detected_path}
                    </div>
                  </div>
                )}

                {selectedApp.worker_path && (
                  <div className="space-y-1 text-xs">
                    <div style={{ color: "var(--cemp-text-muted)" }}>Worker Path</div>
                    <div
                      className="font-mono-code break-all rounded border px-2 py-1 text-[11px]"
                      style={{
                        backgroundColor: "var(--cemp-surface-muted)",
                        borderColor: "var(--cemp-border)",
                      }}
                    >
                      {selectedApp.worker_path}
                    </div>
                  </div>
                )}

                {selectedApp.configuration_requirements.length > 0 && (
                  <div className="space-y-1 text-xs pt-1">
                    <div
                      className="flex items-center gap-1 font-semibold"
                      style={{ color: "var(--cemp-text-muted)" }}
                    >
                      <ShieldCheck className="h-3.5 w-3.5" />
                      Prerequisites & Requirements
                    </div>
                    <ul
                      className="list-disc pl-4 space-y-0.5 text-[11.5px]"
                      style={{ color: "var(--cemp-text-secondary)" }}
                    >
                      {selectedApp.configuration_requirements.map((req, idx) => (
                        <li key={idx}>{req}</li>
                      ))}
                    </ul>
                  </div>
                )}
              </>
            )}
          </div>
        </div>
      </section>
    </div>
  );
};
