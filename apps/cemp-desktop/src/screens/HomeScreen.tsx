import React from "react";
import { IntegrationStrip } from "../components/IntegrationStrip";
import { ServerDial } from "../components/ServerDial";
import type {
  AgentClientInfo,
  IntegrationInventoryItem,
  ServerStatusSnapshot,
} from "../types/cemp";

interface HomeScreenProps {
  integrations: IntegrationInventoryItem[];
  serverStatus: ServerStatusSnapshot | null;
  agents: AgentClientInfo[];
  busyAction: string | null;
  onToggleServer: () => void;
  onConnectAntigravity: (client: AgentClientInfo) => void;
}

function formatHostPort(endpoint: string | null): string | null {
  if (!endpoint) return null;
  return endpoint.replace(/^https?:\/\//, "").replace(/\/mcp$/, "");
}

export const HomeScreen: React.FC<HomeScreenProps> = ({
  integrations,
  serverStatus,
  agents,
  busyAction,
  onToggleServer,
  onConnectAntigravity,
}) => {
  const state = serverStatus?.state ?? "STOPPED";
  const endpointLabel = formatHostPort(serverStatus?.endpoint ?? null);

  let statusLine = `— ${state}`;
  let statusTitle = serverStatus?.last_message ?? state;
  if (state === "RUNNING" && endpointLabel) {
    statusLine = `— RUNNING · ${endpointLabel}`;
    statusTitle = serverStatus?.endpoint ?? statusLine;
  } else if (state === "FAILED" && serverStatus?.last_error) {
    statusLine = `— FAILED · ${serverStatus.last_error}`;
    statusTitle = serverStatus.last_error;
  }

  const antigravity = agents.find((a) => a.id === "antigravity");

  let agyContent: React.ReactNode = null;
  if (antigravity) {
    if (antigravity.status === "CONNECTED") {
      agyContent = (
        <span
          className="font-mono-num text-xs"
          style={{ color: "var(--ok)" }}
        >
          Antigravity · connected
        </span>
      );
    } else if (antigravity.status === "RESTART_REQUIRED") {
      agyContent = (
        <span
          className="font-mono-num text-xs"
          style={{ color: "var(--ink-muted)" }}
        >
          Antigravity · reload required
        </span>
      );
    } else if (antigravity.status === "CONFIGURATION_INSTALLED") {
      agyContent = (
        <span
          className="font-mono-num text-xs"
          style={{ color: "var(--ink-muted)" }}
        >
          Antigravity · configured
        </span>
      );
    } else if (!antigravity.installed) {
      agyContent = (
        <span
          className="font-mono-num text-xs"
          style={{ color: "var(--ink-muted)" }}
        >
          Antigravity · not installed
        </span>
      );
    } else {
      agyContent = (
        <button
          type="button"
          onClick={() => onConnectAntigravity(antigravity)}
          className="border px-4 py-1.5 text-xs font-medium tracking-wide"
          style={{
            borderColor: "var(--rule)",
            borderRadius: "2px",
            color: "var(--ink)",
          }}
        >
          Connect Antigravity
        </button>
      );
    }
  }

  return (
    <div className="flex flex-1 flex-col min-h-0">
      <IntegrationStrip integrations={integrations} />

      <div className="flex-1 flex flex-col items-center justify-center px-5 py-6 space-y-6">
        <ServerDial
          state={state}
          busy={busyAction === "server"}
          onPress={onToggleServer}
        />

        <div className="w-full text-center space-y-4">
          <div
            className="font-mono-num text-xs truncate px-2"
            style={{
              color: state === "FAILED" ? "var(--danger)" : "var(--ink-muted)",
            }}
            title={statusTitle}
          >
            {statusLine}
          </div>

          <div className="flex justify-center pt-1">{agyContent}</div>
        </div>
      </div>
    </div>
  );
};
