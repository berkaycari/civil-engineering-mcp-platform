import React, { useMemo, useState } from "react";
import {
  Bot,
  Check,
  Code2,
  Copy,
  FileCode2,
  Link2,
  Link2Off,
  Orbit,
  RefreshCw,
  Sparkles,
  Terminal,
} from "lucide-react";
import type { TranslationDict } from "../i18n/translations";
import type {
  AgentClientId,
  AgentClientInfo,
  AgentConnectionStatus,
  AgentScope,
  DesktopSettings,
} from "../types/cemp";

interface AgentsScreenProps {
  agents: AgentClientInfo[];
  settings: DesktopSettings | null;
  httpPort: number;
  busyAgentId: string | null;
  onConnect: (client: AgentClientInfo, scope: AgentScope, preferHttp?: boolean) => void;
  onDisconnect: (client: AgentClientInfo, scope: AgentScope) => void;
  onReload?: (client: AgentClientInfo, scope: AgentScope) => Promise<void> | void;
  onScopeChange?: (scope: AgentScope) => void;
  t: TranslationDict;
}

function AgentIcon({ id }: { id: AgentClientId }) {
  switch (id) {
    case "claude_code":
    case "claude_desktop":
      return <Terminal className="w-4 h-4" style={{ color: "var(--primary)" }} />;
    case "vscode":
      return <Code2 className="w-4 h-4" style={{ color: "var(--secondary)" }} />;
    case "openai_codex":
      return <Bot className="w-4 h-4" style={{ color: "var(--tertiary)" }} />;
    case "cursor":
      return <FileCode2 className="w-4 h-4" style={{ color: "var(--secondary)" }} />;
    case "antigravity":
      return <Orbit className="w-4 h-4" style={{ color: "var(--tertiary)" }} />;
    case "gemini_cli":
      return <Sparkles className="w-4 h-4" style={{ color: "var(--primary)" }} />;
    case "opencode":
      return <Terminal className="w-4 h-4" style={{ color: "var(--on-surface-variant)" }} />;
  }
}

function statusLabel(
  status: AgentConnectionStatus,
  t: TranslationDict
): string {
  switch (status) {
    case "CONNECTED":
      return t.agents.statusConnected;
    case "RESTART_REQUIRED":
      return t.agents.statusReload;
    case "CONFIGURATION_INSTALLED":
      return t.agents.statusConfigured;
    case "NOT_CONFIGURED":
    case "DETECTED":
      return t.agents.statusNotConfigured;
    case "NOT_INSTALLED":
      return t.agents.statusNotInstalled;
    case "CONNECTION_FAILED":
      return t.agents.statusFailed;
    case "UNSUPPORTED":
      return t.agents.statusUnsupported;
  }
}

export const AgentsScreen: React.FC<AgentsScreenProps> = ({
  agents,
  settings,
  httpPort,
  busyAgentId,
  onConnect,
  onDisconnect,
  onReload,
  onScopeChange,
  t,
}) => {
  const [scope, setScope] = useState<AgentScope>(
    settings?.default_agent_scope ?? "global"
  );
  const [copiedConfig, setCopiedConfig] = useState(false);
  const [reloadingId, setReloadingId] = useState<string | null>(null);
  const [reloadNotice, setReloadNotice] = useState<
    Record<string, { ok: boolean; msg: string }>
  >({});

  const handleScopeSelect = (nextScope: AgentScope) => {
    setScope(nextScope);
    onScopeChange?.(nextScope);
  };

  const handleReloadClick = async (
    client: AgentClientInfo,
    effectiveScope: AgentScope
  ) => {
    if (!onReload) return;
    setReloadingId(client.id);
    try {
      await onReload(client, effectiveScope);
      setReloadNotice((prev) => ({
        ...prev,
        [client.id]: { ok: true, msg: t.agents.reloadSuccess },
      }));
    } catch (err) {
      setReloadNotice((prev) => ({
        ...prev,
        [client.id]: {
          ok: false,
          msg: err instanceof Error ? err.message : t.agents.reloadFailed,
        },
      }));
    } finally {
      setReloadingId(null);
    }
  };

  const activeCount = agents.filter((a) => a.configured).length;
  const endpointUrl = `http://127.0.0.1:${httpPort}/mcp`;

  const mcpSnippet = useMemo(
    () =>
      JSON.stringify(
        {
          mcpServers: {
            [settings?.agent_server_name || "cemp"]: {
              url: endpointUrl,
            },
          },
        },
        null,
        2
      ),
    [endpointUrl, settings?.agent_server_name]
  );

  const handleCopyConfig = async () => {
    try {
      await navigator.clipboard.writeText(mcpSnippet);
      setCopiedConfig(true);
      setTimeout(() => setCopiedConfig(false), 1800);
    } catch {
      // Clipboard may be unavailable in test environments
    }
  };

  return (
    <div className="flex flex-1 flex-col gap-4 pb-4 screen-enter">
      {/* Header + Scope Toggle */}
      <div className="flex items-center justify-between pt-1 gap-2">
        <div className="flex items-center gap-2 min-w-0">
          <h1
            className="text-base font-semibold tracking-tight truncate"
            style={{ color: "var(--on-surface)" }}
          >
            {t.agents.title}
          </h1>
          <span
            className="flex items-center gap-1 px-2 py-0.5 rounded-full font-mono-num text-[11px] font-medium shrink-0"
            style={{
              backgroundColor: "var(--surface-high)",
              color: "var(--primary)",
            }}
          >
            <span
              className="w-1.5 h-1.5 rounded-full"
              style={{ backgroundColor: "var(--primary)" }}
            />
            {activeCount} {t.agents.activeSuffix}
          </span>
        </div>

        <div
          className="inline-flex p-0.5 rounded-lg shrink-0"
          style={{ backgroundColor: "var(--surface-lowest)" }}
          role="group"
          aria-label="Configuration scope"
        >
          {(["global", "workspace"] as const).map((opt) => {
            const active = scope === opt;
            return (
              <button
                key={opt}
                type="button"
                onClick={() => handleScopeSelect(opt)}
                className="px-2.5 py-1 rounded-md font-mono-num text-[11px] font-medium transition-all cursor-pointer"
                style={{
                  backgroundColor: active ? "var(--primary)" : "transparent",
                  color: active
                    ? "var(--on-primary)"
                    : "var(--on-surface-variant)",
                }}
              >
                {opt === "global"
                  ? t.agents.scopeGlobal
                  : t.agents.scopeWorkspace}
              </button>
            );
          })}
        </div>
      </div>

      {/* 7 Agent Cards */}
      <div className="flex flex-col gap-2">
        {agents.map((client) => {
          const effectiveScope = client.supports_workspace ? scope : "global";
          const label = statusLabel(client.status, t);
          const isBusy = busyAgentId === client.id;
          const isDisconnect = client.configured;
          const isActive =
            client.status === "CONNECTED" ||
            client.status === "RESTART_REQUIRED" ||
            client.status === "CONFIGURATION_INSTALLED";
          const isFailed = client.status === "CONNECTION_FAILED";
          const disabled = !client.supported_on_os || isBusy;
          const showReload =
            Boolean(onReload) &&
            (client.configured ||
              client.status === "RESTART_REQUIRED" ||
              client.status === "CONFIGURATION_INSTALLED" ||
              client.status === "CONNECTION_FAILED");
          const isReloading = reloadingId === client.id;
          const notice = reloadNotice[client.id];

          return (
            <div
              key={client.id}
              className="p-3 rounded-xl flex flex-col gap-2 transition-all"
              style={{
                backgroundColor: "var(--surface-card)",
                opacity: client.installed || client.configured ? 1 : 0.88,
              }}
            >
              <div className="flex items-center justify-between gap-2">
                <div className="flex items-center gap-2.5 min-w-0">
                  <div
                    className="w-9 h-9 rounded-lg flex items-center justify-center shrink-0"
                    style={{ backgroundColor: "var(--surface-highest)" }}
                  >
                    <AgentIcon id={client.id} />
                  </div>
                  <div className="flex flex-col min-w-0">
                    <div className="flex items-center gap-1.5">
                      <span
                        className="text-sm font-medium truncate"
                        style={{ color: "var(--on-surface)" }}
                      >
                        {client.name}
                      </span>
                      <span
                        className="w-1.5 h-1.5 rounded-full shrink-0"
                        style={{
                          backgroundColor: isFailed
                            ? "var(--error)"
                            : isActive
                            ? "var(--tertiary)"
                            : "var(--outline)",
                        }}
                      />
                    </div>
                    <span
                      className="font-mono-num text-[11px] truncate"
                      style={{
                        color: isFailed
                          ? "var(--error)"
                          : isActive
                          ? "var(--on-surface-variant)"
                          : "var(--outline)",
                      }}
                    >
                      {label}
                    </span>
                  </div>
                </div>

                <div className="flex items-center gap-1.5 shrink-0">
                  {client.id === "openai_codex" && client.configured && (
                    <button
                      type="button"
                      disabled={disabled}
                      title={t.agents.codexHttpNotice}
                      onClick={() => onConnect(client, effectiveScope, true)}
                      className="px-3 py-1.5 rounded-full text-[11px] font-semibold disabled:opacity-45 cursor-pointer"
                      style={{ backgroundColor: "var(--surface-high)", color: "var(--primary)" }}
                    >
                      {t.agents.codexHttp}
                    </button>
                  )}
                  {showReload && (
                    <button
                      type="button"
                      disabled={isReloading || isBusy}
                      aria-label={`${t.agents.reloadBtn} ${client.name}`}
                      onClick={() => void handleReloadClick(client, effectiveScope)}
                      className="px-2.5 py-1.5 rounded-full font-mono-num text-[11px] font-medium flex items-center gap-1 shrink-0 transition-all active:scale-95 disabled:opacity-45 cursor-pointer"
                      style={{
                        backgroundColor: "var(--surface-high)",
                        color: "var(--on-surface)",
                      }}
                    >
                      <RefreshCw
                        className={`w-3 h-3 ${isReloading ? "animate-spin" : ""}`}
                      />
                      <span>
                        {isReloading
                          ? t.agents.reloadingBtn
                          : t.agents.reloadBtn}
                      </span>
                    </button>
                  )}
                  <button
                    type="button"
                    disabled={disabled}
                    onClick={() =>
                      isDisconnect
                        ? onDisconnect(client, effectiveScope)
                        : onConnect(client, effectiveScope)
                    }
                    className="px-3 py-1.5 rounded-full font-mono-num text-[11px] font-semibold flex items-center gap-1.5 shrink-0 transition-all active:scale-95 disabled:opacity-45 cursor-pointer"
                    style={
                      isDisconnect
                        ? {
                            backgroundColor: "var(--surface-high)",
                            color: "var(--error)",
                          }
                        : {
                            backgroundColor: "var(--primary)",
                            color: "var(--on-primary)",
                            boxShadow: "0 0 12px rgba(195, 192, 255, 0.14)",
                          }
                    }
                  >
                    {isDisconnect ? (
                      <Link2Off className="w-3.5 h-3.5" />
                    ) : (
                      <Link2 className="w-3.5 h-3.5" />
                    )}
                    <span>
                      {isBusy
                        ? t.agents.workingBtn
                        : isDisconnect
                        ? t.agents.disconnectBtn
                        : t.agents.connectBtn}
                    </span>
                  </button>
                </div>
              </div>

              {client.status_detail && (
                <p
                  className="text-[11px] leading-snug line-clamp-2 pl-11"
                  style={{
                    color: isFailed
                      ? "var(--error)"
                      : "var(--on-surface-variant)",
                  }}
                  title={client.status_detail}
                >
                  {client.status_detail}
                </p>
              )}
              {notice && (
                <p
                  className="font-mono-num text-[10px] pl-11"
                  style={{
                    color: notice.ok ? "var(--tertiary)" : "var(--error)",
                  }}
                >
                  {notice.msg}
                </p>
              )}
            </div>
          );
        })}
      </div>

      {/* Minimalist MCP JSON Block for Custom / Other Agents */}
      <div
        className="flex flex-col rounded-xl p-3 gap-2"
        style={{ backgroundColor: "var(--surface-card)" }}
      >
        <div className="flex items-center justify-between">
          <span
            className="font-mono-num text-xs font-medium"
            style={{ color: "var(--on-surface)" }}
          >
            {t.agents.mcpConfigTitle}
          </span>
          <span
            className="font-mono-num text-[11px]"
            style={{ color: "var(--on-surface-variant)" }}
          >
            mcp.json
          </span>
        </div>

        <pre
          className="w-full p-3 rounded-lg font-mono-num text-[11px] leading-relaxed overflow-x-auto"
          style={{
            backgroundColor: "var(--surface-lowest)",
            color: "var(--on-surface)",
          }}
        >
          <code>{mcpSnippet}</code>
        </pre>

        <div className="flex items-center justify-between pt-1 gap-2">
          <span
            className="text-[11px] truncate"
            style={{ color: "var(--outline)" }}
          >
            {t.agents.configNote}
          </span>
          <button
            type="button"
            onClick={() => void handleCopyConfig()}
            className="px-3 py-1 rounded-full font-mono-num text-[11px] font-medium flex items-center gap-1.5 shrink-0 transition-all active:scale-95 cursor-pointer"
            style={{
              backgroundColor: copiedConfig
                ? "var(--primary)"
                : "var(--surface-high)",
              color: copiedConfig ? "var(--on-primary)" : "var(--on-surface)",
            }}
          >
            {copiedConfig ? (
              <Check className="w-3.5 h-3.5" />
            ) : (
              <Copy className="w-3.5 h-3.5" style={{ color: "var(--primary)" }} />
            )}
            <span>{copiedConfig ? t.agents.copiedBtn : t.agents.copyBtn}</span>
          </button>
        </div>
      </div>
    </div>
  );
};
