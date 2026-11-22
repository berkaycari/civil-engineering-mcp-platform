import React, { useEffect, useMemo, useRef, useState } from "react";
import { Pause, Play, Search, Trash2 } from "lucide-react";
import type { DesktopLogEntry, LogLevel } from "../types/cemp";
import { StatusBadge } from "../components/StatusBadge";

interface LogsPageProps {
  logs: DesktopLogEntry[];
  logDir: string;
  onClearDisplay: () => void;
}

export const LogsPage: React.FC<LogsPageProps> = ({
  logs,
  logDir,
  onClearDisplay,
}) => {
  const [search, setSearch] = useState("");
  const [levelFilter, setLevelFilter] = useState<LogLevel | "ALL">("ALL");
  const [autoScroll, setAutoScroll] = useState(true);
  const [paused, setPaused] = useState(false);
  const [pausedSnapshot, setPausedSnapshot] = useState<DesktopLogEntry[] | null>(
    null
  );
  const endRef = useRef<HTMLDivElement | null>(null);

  const displayedSource = paused && pausedSnapshot ? pausedSnapshot : logs;

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    return displayedSource.filter((entry) => {
      if (levelFilter !== "ALL" && entry.level !== levelFilter) return false;
      if (!q) return true;
      return (
        entry.message.toLowerCase().includes(q) ||
        entry.subsystem.toLowerCase().includes(q) ||
        (entry.details?.toLowerCase().includes(q) ?? false)
      );
    });
  }, [displayedSource, search, levelFilter]);

  useEffect(() => {
    if (autoScroll && !paused && endRef.current) {
      endRef.current.scrollIntoView({ behavior: "auto" });
    }
  }, [filtered.length, autoScroll, paused]);

  const togglePause = () => {
    if (!paused) {
      setPausedSnapshot(logs);
      setPaused(true);
    } else {
      setPausedSnapshot(null);
      setPaused(false);
    }
  };

  const levelTone = (lvl: LogLevel) => {
    switch (lvl) {
      case "ERROR":
        return "danger";
      case "WARN":
        return "warning";
      case "INFO":
        return "info";
      default:
        return "neutral";
    }
  };

  return (
    <div className="flex h-full flex-col space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-lg font-bold tracking-tight">Logs</h1>
          <p className="text-xs" style={{ color: "var(--cemp-text-muted)" }}>
            Live redacted process supervisor & server diagnostics · Persistent path:{" "}
            <span className="font-mono-code">{logDir || "—"}</span>
          </p>
        </div>

        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={togglePause}
            className="inline-flex items-center gap-1.5 rounded border px-2.5 py-1.5 text-xs font-medium"
            style={{
              borderColor: "var(--cemp-border-strong)",
              color: "var(--cemp-text-secondary)",
            }}
          >
            {paused ? (
              <>
                <Play className="h-3.5 w-3.5" />
                Resume
              </>
            ) : (
              <>
                <Pause className="h-3.5 w-3.5" />
                Pause
              </>
            )}
          </button>

          <label className="inline-flex items-center gap-1.5 text-xs cursor-pointer select-none px-2">
            <input
              type="checkbox"
              checked={autoScroll}
              onChange={(e) => setAutoScroll(e.target.checked)}
            />
            Auto-scroll
          </label>

          <button
            type="button"
            onClick={() => {
              setPausedSnapshot(null);
              onClearDisplay();
            }}
            className="inline-flex items-center gap-1.5 rounded border px-2.5 py-1.5 text-xs font-medium"
            style={{
              borderColor: "var(--cemp-border-strong)",
              color: "var(--cemp-text-secondary)",
            }}
          >
            <Trash2 className="h-3.5 w-3.5" />
            Clear Display
          </button>
        </div>
      </div>

      {/* Filters */}
      <div className="flex flex-wrap items-center gap-2.5">
        <div className="relative flex-1 min-w-56">
          <Search
            className="absolute left-2.5 top-2 h-3.5 w-3.5"
            style={{ color: "var(--cemp-text-muted)" }}
          />
          <input
            type="text"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder="Filter logs by subsystem, message, or error details..."
            aria-label="Search logs"
            className="w-full rounded border pl-8 pr-3 py-1.5 text-xs outline-none"
            style={{
              backgroundColor: "var(--cemp-surface)",
              borderColor: "var(--cemp-border-strong)",
              color: "var(--cemp-text)",
            }}
          />
        </div>

        <select
          aria-label="Log level filter"
          value={levelFilter}
          onChange={(e) => setLevelFilter(e.target.value as LogLevel | "ALL")}
          className="rounded border px-2.5 py-1.5 text-xs outline-none"
          style={{
            backgroundColor: "var(--cemp-surface)",
            borderColor: "var(--cemp-border-strong)",
            color: "var(--cemp-text)",
          }}
        >
          <option value="ALL">Level: ALL</option>
          <option value="INFO">INFO</option>
          <option value="WARN">WARN</option>
          <option value="ERROR">ERROR</option>
          <option value="DEBUG">DEBUG</option>
        </select>
      </div>

      {/* Log Stream */}
      <div
        className="flex-1 min-h-0 overflow-y-auto rounded-md border font-mono-code text-[11.5px] divide-y"
        style={{
          backgroundColor: "var(--cemp-surface)",
          borderColor: "var(--cemp-border)",
        }}
      >
        {filtered.length === 0 ? (
          <div
            className="p-6 text-center text-xs"
            style={{ color: "var(--cemp-text-muted)" }}
          >
            No log entries match the current filters.
          </div>
        ) : (
          filtered.map((entry) => (
            <div
              key={entry.id}
              className="px-3 py-2 space-y-1 border-b"
              style={{ borderColor: "var(--cemp-border)" }}
            >
              <div className="flex flex-wrap items-center gap-2">
                <span style={{ color: "var(--cemp-text-muted)" }}>
                  {entry.timestamp}
                </span>
                <StatusBadge label={entry.level} tone={levelTone(entry.level)} />
                <span
                  className="font-semibold"
                  style={{ color: "var(--cemp-accent)" }}
                >
                  [{entry.subsystem}]
                </span>
                <span className="break-all" style={{ color: "var(--cemp-text)" }}>
                  {entry.message}
                </span>
              </div>
              {entry.details && (
                <div
                  className="pl-4 text-[11px] break-all"
                  style={{ color: "var(--cemp-text-secondary)" }}
                >
                  {entry.details}
                </div>
              )}
            </div>
          ))
        )}
        <div ref={endRef} />
      </div>
    </div>
  );
};
