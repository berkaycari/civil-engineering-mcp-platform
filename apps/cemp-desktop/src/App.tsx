import React, { useCallback, useEffect, useRef, useState } from "react";
import { version } from "../package.json";
import { BottomNav } from "./components/BottomNav";
import { ConfirmDialog } from "./components/ConfirmDialog";
import { TopBar } from "./components/TopBar";
import { UnsavedChangesDialog } from "./components/UnsavedChangesDialog";
import { UpdateDialog } from "./components/UpdateDialog";
import { getTranslations, resolveLanguage } from "./i18n/translations";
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
  DesktopLogEntry,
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

const MIN_INTEGRATION_SCAN_MS = 2400;

type PendingConfirmation =
  | {
      kind: "connect";
      preferHttp?: boolean;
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

  const [appInfo, setAppInfo] = useState<AppInfoResponse | null>(null);
  const [settings, setSettings] = useState<DesktopSettings | null>(null);
  const [serverStatus, setServerStatus] = useState<ServerStatusSnapshot | null>(
    null
  );
  const [catalog, setCatalog] = useState<ToolCatalogResponse | null>(null);
  const [integrations, setIntegrations] =
    useState<PlatformIntegrationsReport | null | "unavailable">(null);
  const integrationScan = useRef(0);
  const [profiles, setProfiles] = useState<ProfileOptionInfo[]>([]);
  const [agents, setAgents] = useState<AgentClientInfo[]>([]);
  const [logs, setLogs] = useState<DesktopLogEntry[]>([]);
  const agentScopeRef = useRef<AgentScope>("global");
  const lastSessionSigRef = useRef<string>("");

  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [busyAgentId, setBusyAgentId] = useState<string | null>(null);
  const [errorBanner, setErrorBanner] = useState<string | null>(null);
  const [confirmState, setConfirmState] = useState<PendingConfirmation | null>(
    null
  );
  const [availableUpdate, setAvailableUpdate] =
    useState<UpdateCheckResult | null>(null);

  const lang = resolveLanguage(settings?.language);
  const t = getTranslations(lang);

  const [settingsDirty, setSettingsDirty] = useState(false);
  const [pendingNav, setPendingNav] = useState<AppScreen | null>(null);
  const [leavingBusy, setLeavingBusy] = useState(false);
  const settingsController = useRef<{ save: () => Promise<boolean> } | null>(
    null
  );

  const handleNavSelect = (next: AppScreen) => {
    if (screen === "settings" && next !== "settings" && settingsDirty) {
      setPendingNav(next);
      return;
    }
    setScreen(next);
  };

  const handleSaveAndLeave = async () => {
    if (!pendingNav) return;
    setLeavingBusy(true);
    try {
      const ok = (await settingsController.current?.save()) ?? false;
      if (ok) {
        setScreen(pendingNav);
        setPendingNav(null);
      } else {
        // Validation/save error stays visible on Settings screen.
        setPendingNav(null);
      }
    } finally {
      setLeavingBusy(false);
    }
  };

  const handleDiscardAndLeave = () => {
    if (!pendingNav) return;
    setScreen(pendingNav);
    setPendingNav(null);
  };

  const refreshLogs = useCallback(async () => {
    try {
      const entries = await api.getServerLogs();
      setLogs(entries);
    } catch {
      // Non-fatal
    }
  }, [api]);

  const loadAll = useCallback(async () => {
    try {
      const [info, cfg, status, cat, profs, agentList, logList] =
        await Promise.all([
          api.getAppInfo(),
          api.getSettings(),
          api.getServerStatus(),
          api.getToolCatalog(),
          api.getProfiles(),
          api.detectAgentClients(),
          api.getServerLogs().catch(() => [] as DesktopLogEntry[]),
        ]);
      setAppInfo(info);
      setSettings(cfg);
      setServerStatus(status);
      setCatalog(cat);
      setProfiles(profs);
      setAgents(agentList);
      setLogs(logList);
    } catch (err) {
      setErrorBanner(err instanceof Error ? err.message : String(err));
    }
  }, [api]);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  const scanIntegrations = useCallback(async () => {
    const request = ++integrationScan.current;
    setIntegrations(null);
    const [report] = await Promise.all([
      api.getIntegrations().catch(() => "unavailable" as const),
      new Promise<void>(resolve => window.setTimeout(resolve, MIN_INTEGRATION_SCAN_MS)),
    ]);
    if (request === integrationScan.current) setIntegrations(report);
  }, [api]);

  useEffect(() => {
    void scanIntegrations();
    return () => {
      integrationScan.current += 1;
    };
  }, [scanIntegrations]);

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
        void refreshLogs();
      })
      .then((u) => unlisteners.push(u))
      .catch(() => {});

    void api
      .onAgentChanged((updated) => {
        setAgents((prev) =>
          prev.map((item) => (item.id === updated.id ? updated : item))
        );
        void refreshLogs();
      })
      .then((u) => unlisteners.push(u))
      .catch(() => {});

    return () => {
      for (const unlisten of unlisteners) unlisten();
    };
  }, [api, refreshLogs]);

  const refreshAgentsForCurrentScope = useCallback(
    async (scope: AgentScope = agentScopeRef.current) => {
      const list =
        scope === "workspace"
          ? await api.detectAgentClientsForScope("workspace")
          : await api.detectAgentClients();
      setAgents(list);
      return list;
    },
    [api]
  );

  // STDIO telemetry remains available when the managed HTTP server is stopped.
  useEffect(() => {
    if (serverStatus?.state !== "RUNNING") {
      lastSessionSigRef.current = "";
    }
    let cancelled = false;
    const timer = window.setInterval(() => {
      void api
        .getServerStatus()
        .then((snap) => {
          if (cancelled) return;
          setServerStatus(snap);
          if (snap.state !== "RUNNING") return;
          const sessionSig = `${snap.connected_sessions}:${(snap.active_sessions ?? [])
            .map((s) => `${s.session_id}:${s.client_name ?? ""}`)
            .sort()
            .join(",")}`;
          if (sessionSig !== lastSessionSigRef.current) {
            lastSessionSigRef.current = sessionSig;
            void refreshAgentsForCurrentScope().catch(() => {});
          }
        })
        .catch(() => {});
    }, 2000);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [api, serverStatus?.state, refreshAgentsForCurrentScope]);

  // Refresh live server & agent statuses whenever the user opens the Agents tab
  useEffect(() => {
    if (screen !== "agents") return;
    void api
      .getServerStatus()
      .then((snap) => {
        setServerStatus(snap);
        return refreshAgentsForCurrentScope();
      })
      .catch(() => {});
  }, [api, screen, refreshAgentsForCurrentScope]);

  // Always dark theme matching Stitch design
  useEffect(() => {
    document.documentElement.classList.add("dark");
    document.documentElement.setAttribute("data-theme", "dark");
    document.documentElement.lang = lang;
  }, [lang]);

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
      await refreshLogs();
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
      await refreshLogs();
    } catch (err) {
      setErrorBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setBusyAction(null);
    }
  };

  const handleConfirmAgent = async (targetPathOverride?: string) => {
    if (!confirmState || !settings) return;
    const current = confirmState;
    setConfirmState(null);
    setBusyAgentId(current.client.id);
    setErrorBanner(null);
    const trimmedOverride = targetPathOverride?.trim() || undefined;
    try {
      if (current.kind === "connect") {
        await api.connectAgent({
          client_id: current.client.id,
          scope: current.scope,
          workspace_path: settings.workspace_path,
          server_name: settings.agent_server_name,
          authorized: true,
          overwrite_existing: current.client.configured,
          prefer_codex_http: current.preferHttp,
          config_path_override: trimmedOverride,
        });
      } else {
        await api.disconnectAgent({
          client_id: current.client.id,
          scope: current.scope,
          workspace_path: settings.workspace_path,
          server_name: settings.agent_server_name,
          authorized: true,
          config_path_override: trimmedOverride,
        });
      }
      const [status, agentList] = await Promise.all([
        api.getServerStatus(),
        api.detectAgentClients(),
      ]);
      setServerStatus(status);
      setAgents(agentList);
      await refreshLogs();
    } catch (err) {
      setErrorBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setBusyAgentId(null);
    }
  };

  const toolCount = catalog ? catalog.snapshot.total_tools : null;
  const confirmTargetPath = confirmState
    ? (confirmState.scope === "workspace" && confirmState.client.supports_workspace
        ? confirmState.client.workspace_config_path
        : confirmState.client.global_config_path) ??
      confirmState.client.active_config_path ??
      "—"
    : "—";
  const confirmExamplePath = confirmState
    ? (confirmState.scope === "workspace" && confirmState.client.supports_workspace
        ? confirmState.client.example_workspace_config_path
        : confirmState.client.example_global_config_path) ??
      (confirmState.scope === "workspace" && confirmState.client.supports_workspace
        ? confirmState.client.workspace_config_path
        : confirmState.client.global_config_path)
    : null;

  return (
    <div
      className="flex min-h-screen w-full flex-col"
      style={{ backgroundColor: "var(--surface)", color: "var(--on-surface)" }}
    >
      <TopBar
          appVersion={appInfo?.app_version ?? version}
        toolCount={toolCount}
        serverRunning={serverStatus?.state === "RUNNING"}
        t={t}
      />

      <main className="flex flex-1 flex-col pt-16 pb-20 px-4">
        {errorBanner && (
          <div
            className="mb-3 rounded-lg px-3 py-2 flex items-center justify-between gap-2 text-xs"
            style={{
              backgroundColor: "var(--error-container)",
              color: "#ffdad6",
            }}
          >
            <span className="truncate" title={errorBanner}>
              {errorBanner}
            </span>
            <button
              type="button"
              onClick={() => setErrorBanner(null)}
              className="text-[11px] underline shrink-0 cursor-pointer"
            >
              ×
            </button>
          </div>
        )}

        {screen === "home" && (
          <HomeScreen
            integrations={
              integrations === "unavailable" ? integrations : integrations?.integrations ?? null
            }
            serverStatus={serverStatus}
            agents={agents}
            logs={logs}
            busyAction={busyAction}
            onToggleServer={() => void handleToggleServer()}
            onRestartServer={() => void handleRestartServer()}
            t={t}
            lang={lang}
          />
        )}

        {screen === "tools" && <ToolsScreen catalog={catalog} t={t} />}

        {screen === "agents" && (
          <AgentsScreen
            agents={agents}
            settings={settings}
            httpPort={settings?.http_port ?? 43120}
            busyAgentId={busyAgentId}
            onConnect={(client, scope, preferHttp) =>
              setConfirmState({ kind: "connect", client, scope, preferHttp })
            }
            onDisconnect={(client, scope) =>
              setConfirmState({ kind: "disconnect", client, scope })
            }
            onReload={async (client, scope) => {
              agentScopeRef.current = scope;
              const refreshed = await api.reloadAgentStatus(client.id, scope);
              setAgents((prev) =>
                prev.map((item) => (item.id === refreshed.id ? refreshed : item))
              );
              const [status] = await Promise.all([
                api.getServerStatus(),
                refreshAgentsForCurrentScope(scope).catch(() => {}),
              ]);
              setServerStatus(status);
            }}
            onScopeChange={(scope) => {
              agentScopeRef.current = scope;
              void api
                .detectAgentClientsForScope(scope)
                .then(setAgents)
                .catch(() => {});
            }}
            t={t}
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
              void scanIntegrations();
              const [cat, agentList] = await Promise.all([
                api.getToolCatalog(),
                api.detectAgentClients(),
              ]);
              setCatalog(cat);
              setAgents(agentList);
            }}
            onRestartServer={handleRestartServer}
            onCheckForUpdate={() => api.checkForUpdate()}
            onOpenUpdateDialog={(res) => setAvailableUpdate(res)}
            onOpenConfigDir={() => void api.openConfigDir()}
            onRevealBlenderAddon={() => {
              void api.revealBlenderAddon().catch((error) => {
                setErrorBanner(error instanceof Error ? error.message : String(error));
              });
            }}
            onOpenLogDir={() => void api.openLogDir()}
            onGetSupportSummary={() => api.getSupportSummary()}
            onDirtyChange={setSettingsDirty}
            controllerRef={settingsController}
            t={t}
            lang={lang}
          />
        )}
      </main>

      <BottomNav activeScreen={screen} onSelect={handleNavSelect} t={t} />

      <UnsavedChangesDialog
        open={pendingNav !== null}
        busy={leavingBusy}
        onSaveAndLeave={() => void handleSaveAndLeave()}
        onDiscard={handleDiscardAndLeave}
        onStay={() => setPendingNav(null)}
        t={t}
      />

      <ConfirmDialog
        open={confirmState !== null}
        mode={confirmState?.kind ?? "connect"}
        agentName={confirmState?.kind === "connect" && confirmState.preferHttp
          ? t.agents.codexHttpNotice
          : confirmState?.client.name ?? ""}
        targetPath={confirmTargetPath}
        examplePath={confirmExamplePath}
        onBrowseTargetPath={(currentPath) =>
          api.pickAgentConfigFile(currentPath || undefined)
        }
        onConfirm={(overridePath) => void handleConfirmAgent(overridePath)}
        onCancel={() => setConfirmState(null)}
        t={t}
      />

      <UpdateDialog
        update={availableUpdate}
        onLater={() => setAvailableUpdate(null)}
        onInstall={() => api.installUpdate()}
        onSubscribeProgress={(cb) => api.onUpdateProgress(cb)}
        t={t}
      />
    </div>
  );
};

export default App;
