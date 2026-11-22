import React, { useState } from "react";
import type {
  AgentClientInfo,
  AgentConnectionStatus,
  AgentScope,
  DesktopSettings,
} from "../types/cemp";

interface AgentsScreenProps {
  agents: AgentClientInfo[];
  settings: DesktopSettings | null;
  busyAgentId: string | null;
  onConnect: (client: AgentClientInfo, scope: AgentScope) => void;
  onDisconnect: (client: AgentClientInfo, scope: AgentScope) => void;
}

function statusLabel(status: AgentConnectionStatus): string {
  switch (status) {
    case "CONNECTED":
      return "Connected";
    case "RESTART_REQUIRED":
      return "Reload needed";
    case "CONFIGURATION_INSTALLED":
      return "Configured";
    case "NOT_CONFIGURED":
    case "DETECTED":
      return "Not connected";
    case "NOT_INSTALLED":
      return "Not installed";
    case "CONNECTION_FAILED":
      return "Needs repair";
    case "UNSUPPORTED":
      return "Unsupported";
  }
}

export const AgentsScreen: React.FC<AgentsScreenProps> = ({
  agents,
  settings,
  busyAgentId,
  onConnect,
  onDisconnect,
}) => {
  const [scope, setScope] = useState<AgentScope>(
    settings?.default_agent_scope ?? "global"
  );

  return (
    <div className="flex flex-1 flex-col min-h-0">
      <div
        className="px-4 py-2.5 border-b flex items-center justify-between"
        style={{ borderColor: "var(--rule)", backgroundColor: "var(--paper-2)" }}
      >
        <span className="micro-label font-semibold">Agents</span>
        <div
          className="inline-flex border"
          style={{ borderColor: "var(--rule)", borderRadius: "2px" }}
          role="group"
          aria-label="Configuration scope"
        >
          {(["global", "workspace"] as const).map((opt) => {
            const active = scope === opt;
            return (
              <button
                key={opt}
                type="button"
                onClick={() => setScope(opt)}
                className="px-2.5 py-1 text-[11px] font-medium capitalize"
                style={{
                  backgroundColor: active ? "var(--ink)" : "transparent",
                  color: active ? "var(--paper)" : "var(--ink-muted)",
                }}
              >
                {opt}
              </button>
            );
          })}
        </div>
      </div>

      <div className="flex-1 overflow-y-auto divide-y" style={{ borderColor: "var(--rule)" }}>
        {agents.map((client) => {
          const effectiveScope = client.supports_workspace ? scope : "global";
          const label = statusLabel(client.status);
          const disabled =
            !client.installed ||
            !client.supported_on_os ||
            busyAgentId === client.id;
          const isDisconnect = client.configured;

          return (
            <div
              key={client.id}
              className="px-4 py-3.5 border-b space-y-1.5"
              style={{ borderColor: "var(--rule)" }}
            >
              <div className="flex items-center justify-between gap-3">
                <div>
                  <div className="text-sm font-medium">{client.name}</div>
                  <div
                    className="font-mono-num text-[11px]"
                    style={{
                      color:
                        client.status === "CONNECTED"
                          ? "var(--ok)"
                          : client.status === "CONNECTION_FAILED"
                          ? "var(--danger)"
                          : "var(--ink-muted)",
                    }}
                  >
                    {label}
                  </div>
                </div>

                <button
                  type="button"
                  disabled={disabled}
                  onClick={() =>
                    isDisconnect
                      ? onDisconnect(client, effectiveScope)
                      : onConnect(client, effectiveScope)
                  }
                  className="border px-3 py-1.5 text-xs font-medium disabled:opacity-40"
                  style={{
                    borderColor: isDisconnect ? "var(--danger)" : "var(--rule)",
                    borderRadius: "2px",
                    color: isDisconnect ? "var(--danger)" : "var(--ink)",
                  }}
                >
                  {busyAgentId === client.id
                    ? "Working…"
                    : isDisconnect
                    ? "Disconnect"
                    : "Connect"}
                </button>
              </div>

              {client.status === "RESTART_REQUIRED" && (
                <p
                  className="text-[11px] leading-snug"
                  style={{ color: "var(--ink-muted)" }}
                >
                  {client.reload_guidance}
                </p>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
};
