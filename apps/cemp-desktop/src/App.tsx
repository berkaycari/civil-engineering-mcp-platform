import React, { useCallback, useEffect, useState } from "react";
import { ConfirmDialog } from "./components/ConfirmDialog";
import { Sidebar } from "./components/Sidebar";
import { DashboardPage } from "./pages/DashboardPage";
import { IntegrationsPage } from "./pages/IntegrationsPage";
import { LogsPage } from "./pages/LogsPage";
import { SettingsPage } from "./pages/SettingsPage";
import { ToolCatalogPage } from "./pages/ToolCatalogPage";
import { tauriApi, type CempBackendApi } from "./services/tauriApi";
import type {
  AgentClientInfo,
  AgentScope,
  AppInfoResponse,
  DesktopLogEntry,
  DesktopSettings,
  DesktopTheme,
  NavSection,
  PlatformIntegrationsReport,
  ProfileOptionInfo,
  ServerStatusSnapshot,
  ToolCatalogResponse,
} from "./types/cemp";

interface AppProps {
  api?: CempBackendApi;
}

type PendingConfirmation =
  | {
      kind: "connect";
      client: AgentClientInfo;
      scope: AgentScope;
      overwriteExisting: boolean;
    }
  | {
      kind: "disconnect";
      client: AgentClientInfo;
      scope: AgentScope;
    };

export const App: React.FC<AppProps> = ({ api = tauriApi }) => {
  const [section, setSection] = useState<NavSection>("dashboard");
  const [selectedIntegrationId, setSelectedIntegrationId] = useState<string | null>(null);
  const [appInfo, setAppInfo] = useState<AppInfoResponse | null>(null);
  const [settings, setSettings] = useState<DesktopSettings | null>(null);
  const [serverStatus, setServerStatus] = useState<ServerStatusSnapshot | null>(null);
  const [catalog, setCatalog] = useState<ToolCatalogResponse | null>(null);
  const [integrations, setIntegrations] = useState<PlatformIntegrationsReport | null>(null);
  const [profiles, setProfiles] = useState<ProfileOptionInfo[]>([]);
  const [agents, setAgents] = useState<AgentClientInfo[]>([]);
  const [logs, setLogs] = useState<DesktopLogEntry[]>([]);
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [busyAgentAction, setBusyAgentAction] = useState<string | null>(null);
  const [banner, setBanner] = useState<{ tone: "info" | "error"; text: string } | null>(null);
  const [confirmState, setConfirmState] = useState<PendingConfirmation | null>(null);

  const loadAll = useCallback(async () => {
    try {
      const [info, cfg, status, cat, integ, profs, logList, agentList] =
        await Promise.all([
          api.getAppInfo(),
          api.getSettings(),
          api.getServerStatus(),
          api.getToolCatalog(),
          api.getIntegrations(),
          api.getProfiles(),
          api.getServerLogs(),
          api.detectAgentClients(),
        ]);
      setAppInfo(info);
      setSettings(cfg);
      setServerStatus(status);
      setCatalog(cat);
      setIntegrations(integ);
      setProfiles(profs);
      setLogs(logList);
      setAgents(agentList);
    } catch (err) {
      setBanner({
        tone: "error",
        text: err instanceof Error ? err.message : String(err),
      });
    }
  }, [api]);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  // Subscribe to real-time backend Tauri events
  useEffect(() => {
    const unlisteners: Array<() => void> = [];
    void api
      .onServerStatus((snap) => {
        setServerStatus(snap);
        void api.getToolCatalog().then(setCatalog).catch(() => {});
        void api.detectAgentClients().then(setAgents).catch(() => {});
      })
      .then((u) => unlisteners.push(u))
      .catch(() => {});

    void api
      .onLogEntry((entry) => {
        setLogs((prev) => [...prev.slice(-1499), entry]);
      })
      .then((u) => unlisteners.push(u))
      .catch(() => {});

    void api
      .onAgentChanged((updated) => {
        setAgents((prev) =>
          prev.map((item) => (item.id === updated.id ? updated : item))
        );
      })
      .then((u) => unlisteners.push(u))
      .catch(() => {});

    return () => {
      for (const unlisten of unlisteners) unlisten();
    };
  }, [api]);

  // Apply theme token attribute
  useEffect(() => {
    const theme = settings?.theme ?? "dark";
    const resolved =
      theme === "system"
        ? window.matchMedia?.("(prefers-color-scheme: dark)").matches
          ? "dark"
          : "light"
        : theme;
    document.documentElement.setAttribute("data-theme", resolved);
  }, [settings?.theme]);

  const handleToggleTheme = async () => {
    if (!settings) return;
    const nextTheme: DesktopTheme = settings.theme === "light" ? "dark" : "light";
    const updated = await api.updateSettings({ ...settings, theme: nextTheme });
    setSettings(updated);
  };

  const handleStartServer = async () => {
    setBusyAction("start");
    setBanner(null);
    try {
      const snap = await api.startServer();
      setServerStatus(snap);
      const [cat, agentList] = await Promise.all([
        api.getToolCatalog(),
        api.detectAgentClients(),
      ]);
      setCatalog(cat);
      setAgents(agentList);
    } catch (err) {
      setBanner({
        tone: "error",
        text: err instanceof Error ? err.message : String(err),
      });
    } finally {
      setBusyAction(null);
    }
  };

  const handleStopServer = async () => {
    setBusyAction("stop");
    setBanner(null);
    try {
      const snap = await api.stopServer();
      setServerStatus(snap);
      const [cat, agentList] = await Promise.all([
        api.getToolCatalog(),
        api.detectAgentClients(),
      ]);
      setCatalog(cat);
      setAgents(agentList);
    } catch (err) {
      setBanner({
        tone: "error",
        text: err instanceof Error ? err.message : String(err),
      });
    } finally {
      setBusyAction(null);
    }
  };

  const handleRestartServer = async () => {
    setBusyAction("restart");
    setBanner(null);
    try {
      const snap = await api.restartServer();
      setServerStatus(snap);
      const [cat, agentList] = await Promise.all([
        api.getToolCatalog(),
        api.detectAgentClients(),
      ]);
      setCatalog(cat);
      setAgents(agentList);
    } catch (err) {
      setBanner({
        tone: "error",
        text: err instanceof Error ? err.message : String(err),
      });
    } finally {
      setBusyAction(null);
    }
  };

  const handleConfirmAction = async () => {
    if (!confirmState || !settings) return;
    const current = confirmState;
    setConfirmState(null);
    setBusyAgentAction(current.client.id);
    setBanner(null);
    try {
      if (current.kind === "connect") {
        const result = await api.connectAgent({
          client_id: current.client.id,
          scope: current.scope,
          workspace_path: settings.workspace_path,
          server_name: settings.agent_server_name,
          authorized: true,
          overwrite_existing: current.overwriteExisting,
        });
        setBanner({ tone: "info", text: result.message });
      } else {
        const result = await api.disconnectAgent({
          client_id: current.client.id,
          scope: current.scope,
          workspace_path: settings.workspace_path,
          server_name: settings.agent_server_name,
          authorized: true,
        });
        setBanner({ tone: "info", text: result.message });
      }
      const [status, agentList] = await Promise.all([
        api.getServerStatus(),
        api.detectAgentClients(),
      ]);
      setServerStatus(status);
      setAgents(agentList);
    } catch (err) {
      setBanner({
        tone: "error",
        text: err instanceof Error ? err.message : String(err),
      });
    } finally {
      setBusyAgentAction(null);
    }
  };

  const handleRestoreBackup = async (backupId: string, scope: AgentScope) => {
    setBanner(null);
    try {
      await api.restoreAgentConfiguration(backupId, scope);
      const agentList = await api.detectAgentClients();
      setAgents(agentList);
      setBanner({
        tone: "info",
        text: `Restored agent configuration from backup ${backupId}.`,
      });
    } catch (err) {
      setBanner({
        tone: "error",
        text: err instanceof Error ? err.message : String(err),
      });
    }
  };

  const handleQuickConnectAntigravity = () => {
    const agy = agents.find((a) => a.id === "antigravity");
    if (!agy) {
      setSection("integrations");
      return;
    }
    setConfirmState({
      kind: "connect",
      client: agy,
      scope: settings?.default_agent_scope ?? "global",
      overwriteExisting: agy.configured,
    });
  };

  return (
    <div className="flex h-screen w-screen overflow-hidden">
      <Sidebar
        activeSection={section}
        onSelect={(s) => setSection(s)}
        serverStatus={serverStatus}
        theme={settings?.theme ?? "dark"}
        onToggleTheme={handleToggleTheme}
        cempVersion={appInfo?.cemp_version ?? "0.1.0"}
      />

      <main className="flex-1 min-w-0 overflow-y-auto p-5 flex flex-col space-y-4">
        {banner && (
          <div
            className="flex items-center justify-between gap-3 rounded border px-3 py-2 text-xs"
            style={{
              backgroundColor:
                banner.tone === "error"
                  ? "var(--cemp-danger-bg)"
                  : "var(--cemp-info-bg)",
              borderColor:
                banner.tone === "error"
                  ? "var(--cemp-danger)"
                  : "var(--cemp-info)",
              color:
                banner.tone === "error"
                  ? "var(--cemp-danger)"
                  : "var(--cemp-text)",
            }}
          >
            <span>{banner.text}</span>
            <button
              type="button"
              onClick={() => setBanner(null)}
              className="font-semibold hover:opacity-75"
            >
              Dismiss
            </button>
          </div>
        )}

        <div className="flex-1 min-h-0">
          {section === "dashboard" && (
            <DashboardPage
              serverStatus={serverStatus}
              settings={settings}
              catalog={catalog}
              integrations={integrations}
              profiles={profiles}
              agents={agents}
              busyAction={busyAction}
              onStartServer={handleStartServer}
              onStopServer={handleStopServer}
              onRestartServer={handleRestartServer}
              onNavigate={(sec, integId) => {
                if (integId) setSelectedIntegrationId(integId);
                setSection(sec);
              }}
              onQuickConnectAntigravity={handleQuickConnectAntigravity}
            />
          )}

          {section === "catalog" && <ToolCatalogPage catalog={catalog} />}

          {section === "integrations" && (
            <IntegrationsPage
              integrations={integrations}
              agents={agents}
              settings={settings}
              selectedIntegrationId={selectedIntegrationId}
              busyAgentAction={busyAgentAction}
              onSelectIntegration={(id) => setSelectedIntegrationId(id)}
              onRefresh={() => void loadAll()}
              onRequestConnectAgent={(client, scope, overwriteExisting) =>
                setConfirmState({
                  kind: "connect",
                  client,
                  scope,
                  overwriteExisting,
                })
              }
              onRequestDisconnectAgent={(client, scope) =>
                setConfirmState({ kind: "disconnect", client, scope })
              }
              onRestoreBackup={(id, scope) => void handleRestoreBackup(id, scope)}
            />
          )}

          {section === "logs" && (
            <LogsPage
              logs={logs}
              logDir={appInfo?.log_dir ?? ""}
              onClearDisplay={() => {
                void api.clearServerLogs();
                setLogs([]);
              }}
            />
          )}

          {section === "settings" && (
            <SettingsPage
              settings={settings}
              appInfo={appInfo}
              profiles={profiles}
              onPickWorkspace={() =>
                api.pickWorkspaceDirectory(settings?.workspace_path)
              }
              onSaveSettings={async (updated) => {
                const saved = await api.updateSettings(updated);
                setSettings(saved);
                const [cat, integ, agentList] = await Promise.all([
                  api.getToolCatalog(),
                  api.getIntegrations(),
                  api.detectAgentClients(),
                ]);
                setCatalog(cat);
                setIntegrations(integ);
                setAgents(agentList);
              }}
              onOpenConfigDir={() => void api.openConfigDir()}
            />
          )}
        </div>
      </main>

      <ConfirmDialog
        open={confirmState !== null}
        title={
          confirmState?.kind === "disconnect"
            ? `Disconnect CEMP from ${confirmState.client.name}?`
            : `Authorize ${confirmState?.client.name ?? "Agent"} Configuration Change`
        }
        description={
          confirmState?.kind === "disconnect"
            ? "This removes only the CEMP MCP entry from the selected configuration file. All unrelated MCP servers are preserved and a recovery backup is created first. Note: stopping the CEMP server itself disconnects all active clients."
            : "CEMP Desktop will verify/start the managed CEMP server, create a timestamped backup of the target configuration file, safely merge only the CEMP entry, and validate the resulting JSON."
        }
        details={
          confirmState
            ? [
                `Client: ${confirmState.client.name}`,
                `Scope: ${confirmState.scope}`,
                `Target file: ${
                  (confirmState.scope === "workspace"
                    ? confirmState.client.workspace_config_path
                    : confirmState.client.global_config_path) ?? "default"
                }`,
                `Server entry name: ${settings?.agent_server_name ?? "cemp"}`,
                `Transport: ${confirmState.client.preferred_transport}`,
              ]
            : []
        }
        confirmLabel={
          confirmState?.kind === "disconnect"
            ? "Remove CEMP Entry"
            : confirmState?.overwriteExisting
            ? "Authorize Update / Repair"
            : "Authorize & Connect"
        }
        danger={confirmState?.kind === "disconnect"}
        onConfirm={() => void handleConfirmAction()}
        onCancel={() => setConfirmState(null)}
      />
    </div>
  );
};

export default App;
