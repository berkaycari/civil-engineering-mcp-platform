import React, { useRef } from "react";
import { Play, RefreshCw, Square } from "lucide-react";
import { IntegrationStrip } from "../components/IntegrationStrip";
import { ServerDial } from "../components/ServerDial";
import type { AppLanguage, TranslationDict } from "../i18n/translations";
import type {
  AgentClientInfo,
  DesktopLogEntry,
  IntegrationInventoryItem,
  ServerStatusSnapshot,
} from "../types/cemp";

interface HomeScreenProps {
  integrations: IntegrationInventoryItem[] | null | "unavailable";
  serverStatus: ServerStatusSnapshot | null;
  agents: AgentClientInfo[];
  logs: DesktopLogEntry[];
  busyAction: string | null;
  onToggleServer: () => void;
  onRestartServer: () => void;
  t: TranslationDict;
  lang: AppLanguage;
}

function formatHostPort(endpoint: string | null): string | null {
  if (!endpoint) return null;
  return endpoint.replace(/^https?:\/\//, "").replace(/\/mcp$/, "");
}

function formatUptime(
  seconds: number | null | undefined,
  lang: AppLanguage
): string {
  if (seconds === null || seconds === undefined || seconds < 0) return "—";
  const hrs = Math.floor(seconds / 3600);
  const mins = Math.floor((seconds % 3600) / 60);
  const secs = seconds % 60;
  if (hrs > 0) {
    return lang === "tr"
      ? `${String(hrs).padStart(2, "0")}s ${String(mins).padStart(2, "0")}d`
      : `${String(hrs).padStart(2, "0")}h ${String(mins).padStart(2, "0")}m`;
  }
  return lang === "tr"
    ? `${String(mins).padStart(2, "0")}d ${String(secs).padStart(2, "0")}sn`
    : `${String(mins).padStart(2, "0")}m ${String(secs).padStart(2, "0")}s`;
}

function formatLogTime(timestamp: string): string {
  const idx = timestamp.indexOf("T");
  if (idx !== -1 && timestamp.length >= idx + 6) {
    return timestamp.slice(idx + 1, idx + 6);
  }
  return timestamp.slice(0, 5);
}

function previewLogMessage(message: string): string {
  const preview = /^.{0,240}/su.exec(message)?.[0] ?? message;
  return preview.length < message.length ? preview + "…" : message;
}

export const HomeScreen: React.FC<HomeScreenProps> = ({
  integrations,
  serverStatus,
  agents,
  logs,
  busyAction,
  onToggleServer,
  onRestartServer,
  t,
  lang,
}) => {
  const state = serverStatus?.state ?? "STOPPED";
  const isRunning = state === "RUNNING";
  const isBusy = busyAction === "server" || state === "STARTING" || state === "STOPPING";
  const endpointLabel = formatHostPort(serverStatus?.endpoint ?? null);

  let statusHeading = t.home.statusStopped;
  if (state === "RUNNING") statusHeading = t.home.statusActive;
  else if (state === "STARTING") statusHeading = t.home.statusStarting;
  else if (state === "STOPPING") statusHeading = t.home.statusStopping;
  else if (state === "FAILED") statusHeading = t.home.statusFailed;

  const activeAgentCount = agents.filter((a) => a.configured).length;
  const recentLogs = logs.slice(-4).reverse();
  const feedDrag = useRef<{ pointerId: number; startX: number; startScroll: number } | null>(null);

  return (
    <div className="flex flex-1 flex-col gap-4 screen-enter">
      <IntegrationStrip integrations={integrations} t={t} />

      {/* Center Circular Power Dial */}
      <div className="flex flex-col items-center justify-center py-4">
        <ServerDial
          state={state}
          busy={busyAction === "server"}
          onPress={onToggleServer}
          t={t}
        />

        <div className="flex flex-col items-center mt-5 text-center">
          <span
            className="text-base font-semibold tracking-tight"
            style={{
              color:
                state === "FAILED"
                  ? "var(--error)"
                  : isRunning
                  ? "var(--on-surface)"
                  : "var(--outline)",
            }}
          >
            {statusHeading}
          </span>
          <span
            className="font-mono-num text-xs mt-0.5 max-w-[320px] truncate"
            style={{
              color:
                state === "FAILED"
                  ? "var(--error)"
                  : "var(--on-surface-variant)",
            }}
            title={serverStatus?.last_error ?? serverStatus?.endpoint ?? ""}
          >
            {state === "FAILED" && serverStatus?.last_error
              ? serverStatus.last_error
              : endpointLabel ?? `127.0.0.1:${serverStatus?.workspace_path ? "43120" : "—"}`}
          </span>
        </div>

        {/* Action Pills */}
        <div className="flex items-center gap-2.5 mt-4">
          {isRunning ? (
            <>
              <button
                type="button"
                disabled={isBusy}
                onClick={onRestartServer}
                className="flex items-center gap-1.5 px-3.5 py-1.5 rounded-full text-xs font-medium transition-all active:scale-95 disabled:opacity-50 cursor-pointer"
                style={{
                  backgroundColor: "var(--surface-card)",
                  color: "var(--on-surface)",
                }}
              >
                <RefreshCw
                  className={`w-3.5 h-3.5 ${isBusy ? "animate-spin" : ""}`}
                  style={{ color: "var(--on-surface-variant)" }}
                />
                <span>{t.home.restartBtn}</span>
              </button>
              <button
                type="button"
                disabled={isBusy}
                onClick={onToggleServer}
                className="flex items-center gap-1.5 px-3.5 py-1.5 rounded-full text-xs font-medium transition-all active:scale-95 disabled:opacity-50 cursor-pointer"
                style={{
                  backgroundColor: "var(--surface-card)",
                  color: "var(--error)",
                }}
              >
                <Square className="w-3 h-3 fill-current" />
                <span>{t.home.stopBtn}</span>
              </button>
            </>
          ) : (
            <button
              type="button"
              disabled={isBusy}
              onClick={onToggleServer}
              className="flex items-center gap-1.5 px-4 py-1.5 rounded-full text-xs font-semibold transition-all active:scale-95 disabled:opacity-50 cursor-pointer"
              style={{
                backgroundColor: "var(--primary)",
                color: "var(--on-primary)",
              }}
            >
              <Play className="w-3.5 h-3.5 fill-current" />
              <span>{t.home.startBtn}</span>
            </button>
          )}
        </div>
      </div>

      {/* 2-Column Telemetry Metrics */}
      <div className="grid grid-cols-2 gap-2.5">
        <div
          className="rounded-xl p-3 flex flex-col items-center justify-center text-center"
          style={{ backgroundColor: "var(--surface-low)" }}
        >
          <span className="micro-label" style={{ color: "var(--outline)" }}>
            {t.home.uptimeLabel}
          </span>
          <span
            className="font-mono-num text-sm font-semibold mt-1"
            style={{ color: "var(--on-surface)" }}
          >
            {isRunning
              ? formatUptime(serverStatus?.uptime_seconds, lang)
              : "—"}
          </span>
        </div>

        <div
          className="rounded-xl p-3 flex flex-col items-center justify-center text-center"
          style={{ backgroundColor: "var(--surface-low)" }}
        >
          <span className="micro-label" style={{ color: "var(--outline)" }}>
            {t.home.activeAgentsLabel}
          </span>
          <span
            className="font-mono-num text-sm font-semibold mt-1"
            style={{ color: "var(--on-surface)" }}
          >
            {activeAgentCount} / {agents.length}
          </span>
        </div>
      </div>

      {/* Live Feed */}
      <div
        className="rounded-xl p-3 flex flex-col gap-2"
        style={{ backgroundColor: "var(--surface-lowest)" }}
      >
        <div className="flex items-center justify-between">
          <span className="micro-label" style={{ color: "var(--outline)" }}>
            {t.home.liveFeedLabel}
          </span>
          <span
            className={`w-1.5 h-1.5 rounded-full ${isRunning ? "pulse-dot" : ""}`}
            style={{
              backgroundColor: isRunning ? "var(--tertiary)" : "var(--outline)",
            }}
          />
        </div>

        <div
          role="region"
          aria-label={t.home.liveFeedLabel}
          tabIndex={recentLogs.length > 0 ? 0 : undefined}
          className="flex min-w-0 flex-col gap-1.5 overflow-x-auto font-mono-num text-[11px] cursor-grab select-none active:cursor-grabbing"
          onPointerDown={(event) => {
            const feed = event.currentTarget;
            if (event.pointerType !== "mouse" || event.button !== 0 || feed.scrollWidth <= feed.clientWidth) return;
            feedDrag.current = {
              pointerId: event.pointerId,
              startX: event.clientX,
              startScroll: feed.scrollLeft,
            };
            feed.setPointerCapture(event.pointerId);
          }}
          onPointerMove={(event) => {
            const drag = feedDrag.current;
            if (drag?.pointerId === event.pointerId) {
              event.currentTarget.scrollLeft = drag.startScroll + drag.startX - event.clientX;
            }
          }}
          onLostPointerCapture={() => { feedDrag.current = null; }}
        >
          {recentLogs.length === 0 ? (
            <div style={{ color: "var(--outline)" }}>{t.home.noLogsYet}</div>
          ) : (
            recentLogs.map((entry) => (
              <div key={entry.id} className="flex w-max items-start gap-2 whitespace-nowrap">
                <span
                  className="shrink-0 font-medium"
                  style={{ color: "var(--outline)" }}
                >
                  [{formatLogTime(entry.timestamp)}]
                </span>
                <span
                  style={{
                    color:
                      entry.level === "ERROR"
                        ? "var(--error)"
                        : "var(--on-surface)",
                  }}
                  title={entry.message}
                >
                  {previewLogMessage(entry.message)}
                </span>
              </div>
            ))
          )}
        </div>
      </div>
    </div>
  );
};
