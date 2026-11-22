import React, { useCallback, useEffect, useState } from "react";
import { ConfirmDialog } from "./components/ConfirmDialog";
import { Drawer } from "./components/Drawer";
import { TopBar } from "./components/TopBar";
import { UpdateDialog } from "./components/UpdateDialog";
import { AgentsScreen } from "./screens/AgentsScreen";
import { HomeScreen } from "./screens/HomeScreen";
import { SettingsScreen } from "./screens/SettingsScreen";
import { ToolsScreen } from "./screens/ToolsScreen";
import { tauriApi, type CempBackendApi } from "./services/tauriApi";
import type {
  AgentClientInfo,
  AgentScope,
  AppInfoResponse,
  AppScreen,
  DesktopSettings,
  PlatformIntegrationsReport,
  ProfileOptionInfo,
  ServerStatusSnapshot,
  ToolCatalogResponse,
  UpdateCheckResult,
} from "./types/cemp";

interface AppProps {
  api?: CempBackendApi;
}

type PendingConfirmation =
  | {
      kind: "connect";
      client: AgentClientInfo;
      scope: AgentScope;
    }
  | {
      kind: "disconnect";
      client: AgentClientInfo;
      scope: AgentScope;
    };

export const App: React.FC<AppProps> = ({ api = tauriApi }) => {
  const [screen, setScreen] = useState<AppScreen>("home");
  const [drawerOpen, setDrawerOpen] = useState(false);

  const [appInfo, setAppInfo] = useState<AppInfoResponse | null>(null);
  const [settings, setSettings] = useState<DesktopSettings | null>(null);
  const [serverStatus, setServerStatus] = useState<ServerStatusSnapshot | null>(
    null
  );
  const [catalog, setCatalog] = useState<ToolCatalogResponse | null>(null);
  const [integrations, setIntegrations] =
    useState<PlatformIntegrationsReport | null>(null);
  const [profiles, setProfiles] = useState<ProfileOptionInfo[]>([]);
  const [agents, setAgents] = useState<AgentClientInfo[]>([]);

  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [busyAgentId, setBusyAgentId] = useState<string | null>(null);
  const [errorBanner, setErrorBanner] = useState<string | null>(null);
  const [confirmState, setConfirmState] = useState<PendingConfirmation | null>(
    null
  );
  const [availableUpdate, setAvailableUpdate] =
    useState<UpdateCheckResult | null>(null);

  const loadAll = useCallback(async () => {
    try {
      const [info, cfg, status, cat, integ, profs, agentList] =
        await Promise.all([
          api.getAppInfo(),
          api.getSettings(),
          api.getServerStatus(),
          api.getToolCatalog(),
          api.getIntegrations(),
          api.getProfiles(),
          api.detectAgentClients(),
        ]);
      setAppInfo(info);
      setSettings(cfg);
      setServerStatus(status);
      setCatalog(cat);
      setIntegrations(integ);
      setProfiles(profs);
      setAgents(agentList);
    } catch (err) {
      setErrorBanner(err instanceof Error ? err.message : String(err));
    }
  }, [api]);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  // Startup-only update check: if an update is available show dialog; offline errors are swallowed.
  useEffect(() => {
    void api
      .checkForUpdate()
      .then((res) => {
        if (res.available) setAvailableUpdate(res);
      })
      .catch(() => {});
  }, [api]);

  // Real-time backend status & agent updates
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

  // Apply theme attribute to document root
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

  const handleToggleServer = async () => {
    const state = serverStatus?.state ?? "STOPPED";
    setBusyAction("server");
    setErrorBanner(null);
    try {
      const snap =
        state === "RUNNING" ? await api.stopServer() : await api.startServer();
      setServerStatus(snap);
      const [cat, agentList] = await Promise.all([
        api.getToolCatalog(),
        api.detectAgentClients(),
      ]);
      setCatalog(cat);
      setAgents(agentList);
    } catch (err) {
      setErrorBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setBusyAction(null);
    }
  };

  const handleRestartServer = async () => {
    setBusyAction("server");
    setErrorBanner(null);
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
      setErrorBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setBusyAction(null);
    }
  };

  const handleConfirmAgent = async () => {
    if (!confirmState || !settings) return;
    const current = confirmState;
    setConfirmState(null);
    setBusyAgentId(current.client.id);
    setErrorBanner(null);
    try {
      if (current.kind === "connect") {
        await api.connectAgent({
          client_id: current.client.id,
          scope: current.scope,
          workspace_path: settings.workspace_path,
          server_name: settings.agent_server_name,
          authorized: true,
          overwrite_existing: current.client.configured,
        });
      } else {
        await api.disconnectAgent({
          client_id: current.client.id,
          scope: current.scope,
          workspace_path: settings.workspace_path,
          server_name: settings.agent_server_name,
          authorized: true,
        });
      }
      const [status, agentList] = await Promise.all([
        api.getServerStatus(),
        api.detectAgentClients(),
      ]);
      setServerStatus(status);
      setAgents(agentList);
    } catch (err) {
      setErrorBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setBusyAgentId(null);
    }
  };

  const toolCount = catalog ? catalog.snapshot.total_tools : null;

  return (
    <div className="flex h-screen w-screen flex-col overflow-hidden">
      <TopBar
        onOpenMenu={() => setDrawerOpen(true)}
        toolCount={toolCount}
      />

      {errorBanner && (
        <div
          className="px-4 py-2 border-b flex items-center justify-between gap-2 text-xs"
          style={{ borderColor: "var(--danger)", color: "var(--danger)" }}
        >
          <span className="truncate" title={errorBanner}>
            {errorBanner}
          </span>
          <button
            type="button"
            onClick={() => setErrorBanner(null)}
            className="text-[11px] underline shrink-0"
          >
            Dismiss
          </button>
        </div>
      )}

      <main className="flex flex-1 flex-col min-h-0">
        {screen === "home" && (
          <HomeScreen
            integrations={integrations?.integrations ?? []}
            serverStatus={serverStatus}
            agents={agents}
            busyAction={busyAction}
            onToggleServer={() => void handleToggleServer()}
            onConnectAntigravity={(client) =>
              setConfirmState({
                kind: "connect",
                client,
                scope: settings?.default_agent_scope ?? "global",
              })
            }
          />
        )}

        {screen === "tools" && <ToolsScreen catalog={catalog} />}

        {screen === "agents" && (
          <AgentsScreen
            agents={agents}
            settings={settings}
            busyAgentId={busyAgentId}
            onConnect={(client, scope) =>
              setConfirmState({ kind: "connect", client, scope })
            }
            onDisconnect={(client, scope) =>
              setConfirmState({ kind: "disconnect", client, scope })
            }
          />
        )}

        {screen === "settings" && (
          <SettingsScreen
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
            onRestartServer={handleRestartServer}
            onCheckForUpdate={() => api.checkForUpdate()}
            onOpenUpdateDialog={(res) => setAvailableUpdate(res)}
            onOpenConfigDir={() => void api.openConfigDir()}
            onOpenLogDir={() => void api.openLogDir()}
          />
        )}
      </main>

      <Drawer
        open={drawerOpen}
        activeScreen={screen}
        appVersion={appInfo?.app_version ?? "0.1.0"}
        onSelect={(next) => setScreen(next)}
        onClose={() => setDrawerOpen(false)}
      />

      <ConfirmDialog
        open={confirmState !== null}
        title={
          confirmState?.kind === "disconnect"
            ? `Disconnect ${confirmState.client.name}?`
            : `Authorize ${confirmState?.client.name ?? "Agent"} configuration`
        }
        description={
          confirmState?.kind === "disconnect"
            ? "Removes only the CEMP entry. Unrelated MCP servers remain intact and a backup is saved."
            : "Creates a backup, merges only the CEMP entry, and verifies the resulting configuration."
        }
        details={
          confirmState
            ? [
                `Client: ${confirmState.client.name}`,
                `Scope: ${confirmState.scope}`,
                `Entry: ${settings?.agent_server_name ?? "cemp"}`,
              ]
            : []
        }
        confirmLabel={
          confirmState?.kind === "disconnect" ? "Disconnect" : "Authorize"
        }
        danger={confirmState?.kind === "disconnect"}
        onConfirm={() => void handleConfirmAgent()}
        onCancel={() => setConfirmState(null)}
      />

      <UpdateDialog
        update={availableUpdate}
        onLater={() => setAvailableUpdate(null)}
        onInstall={() => api.installUpdate()}
        onSubscribeProgress={(cb) => api.onUpdateProgress(cb)}
      />
    </div>
  );
};

export default App;
