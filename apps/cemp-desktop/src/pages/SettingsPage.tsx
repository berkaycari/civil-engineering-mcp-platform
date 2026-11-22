import React, { useEffect, useState } from "react";
import { FolderOpen, Save } from "lucide-react";
import type {
  AppInfoResponse,
  DesktopSettings,
  ProfileOptionInfo,
} from "../types/cemp";

interface SettingsPageProps {
  settings: DesktopSettings | null;
  appInfo: AppInfoResponse | null;
  profiles: ProfileOptionInfo[];
  onPickWorkspace: () => Promise<string | null>;
  onSaveSettings: (updated: DesktopSettings) => Promise<void>;
  onOpenConfigDir: () => void;
}

export const SettingsPage: React.FC<SettingsPageProps> = ({
  settings,
  appInfo,
  profiles,
  onPickWorkspace,
  onSaveSettings,
  onOpenConfigDir,
}) => {
  const [draft, setDraft] = useState<DesktopSettings | null>(settings);
  const [saving, setSaving] = useState(false);
  const [feedback, setFeedback] = useState<{
    type: "ok" | "err";
    text: string;
  } | null>(null);

  useEffect(() => {
    setDraft(settings);
  }, [settings]);

  if (!draft) {
    return (
      <div className="text-xs" style={{ color: "var(--cemp-text-muted)" }}>
        Loading settings...
      </div>
    );
  }

  const toggleProfile = (id: string) => {
    const exists = draft.profiles.includes(id);
    const next = exists
      ? draft.profiles.filter((p) => p !== id)
      : [...draft.profiles, id];
    if (next.length === 0) return;
    setDraft({ ...draft, profiles: next });
  };

  const handleBrowse = async () => {
    const picked = await onPickWorkspace();
    if (picked) {
      setDraft({ ...draft, workspace_path: picked });
    }
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setFeedback(null);
    if (!draft.workspace_path.trim()) {
      setFeedback({ type: "err", text: "Workspace path cannot be empty." });
      return;
    }
    if (!draft.auto_port && (draft.http_port < 1024 || draft.http_port > 65535)) {
      setFeedback({
        type: "err",
        text: "HTTP port must be between 1024 and 65535 when automatic port allocation is disabled.",
      });
      return;
    }
    setSaving(true);
    try {
      await onSaveSettings(draft);
      setFeedback({
        type: "ok",
        text: "Settings saved. Restart the managed server if workspace or profile changes should take effect immediately.",
      });
    } catch (err) {
      setFeedback({
        type: "err",
        text: err instanceof Error ? err.message : String(err),
      });
    } finally {
      setSaving(false);
    }
  };

  return (
    <form onSubmit={handleSubmit} className="max-w-3xl space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-lg font-bold tracking-tight">Settings</h1>
          <p className="text-xs" style={{ color: "var(--cemp-text-muted)" }}>
            Configure workspace containment, MCP profiles, local HTTP transport, and preferences.
          </p>
        </div>
        <button
          type="submit"
          disabled={saving}
          className="inline-flex items-center gap-1.5 rounded px-3.5 py-1.5 text-xs font-semibold disabled:opacity-50"
          style={{
            backgroundColor: "var(--cemp-accent)",
            color: "var(--cemp-accent-fg)",
          }}
        >
          <Save className="h-3.5 w-3.5" />
          {saving ? "Saving..." : "Save Settings"}
        </button>
      </div>

      {feedback && (
        <div
          className="rounded border px-3 py-2 text-xs"
          style={{
            backgroundColor:
              feedback.type === "ok"
                ? "var(--cemp-success-bg)"
                : "var(--cemp-danger-bg)",
            borderColor:
              feedback.type === "ok"
                ? "var(--cemp-success)"
                : "var(--cemp-danger)",
            color:
              feedback.type === "ok"
                ? "var(--cemp-success)"
                : "var(--cemp-danger)",
          }}
        >
          {feedback.text}
        </div>
      )}

      {/* Workspace */}
      <section
        className="rounded-md border p-4 space-y-3"
        style={{
          backgroundColor: "var(--cemp-surface)",
          borderColor: "var(--cemp-border)",
        }}
      >
        <h2 className="text-sm font-semibold">Engineering Workspace</h2>
        <div className="flex gap-2">
          <input
            type="text"
            aria-label="Workspace path"
            value={draft.workspace_path}
            onChange={(e) => setDraft({ ...draft, workspace_path: e.target.value })}
            className="font-mono-code flex-1 rounded border px-3 py-1.5 text-xs outline-none"
            style={{
              backgroundColor: "var(--cemp-surface-muted)",
              borderColor: "var(--cemp-border-strong)",
              color: "var(--cemp-text)",
            }}
          />
          <button
            type="button"
            onClick={handleBrowse}
            className="inline-flex items-center gap-1.5 rounded border px-3 py-1.5 text-xs font-medium"
            style={{
              borderColor: "var(--cemp-border-strong)",
              color: "var(--cemp-text)",
            }}
          >
            <FolderOpen className="h-3.5 w-3.5" />
            Browse...
          </button>
        </div>
      </section>

      {/* Profiles */}
      <section
        className="rounded-md border p-4 space-y-3"
        style={{
          backgroundColor: "var(--cemp-surface)",
          borderColor: "var(--cemp-border)",
        }}
      >
        <div className="flex items-center justify-between">
          <h2 className="text-sm font-semibold">MCP Profiles</h2>
          <div className="flex gap-2 text-xs">
            <button
              type="button"
              onClick={() =>
                setDraft({ ...draft, profiles: profiles.map((p) => p.id) })
              }
              className="hover:underline"
              style={{ color: "var(--cemp-accent)" }}
            >
              Select All
            </button>
            <button
              type="button"
              onClick={() => setDraft({ ...draft, profiles: ["core"] })}
              className="hover:underline"
              style={{ color: "var(--cemp-text-secondary)" }}
            >
              Minimal (Core)
            </button>
          </div>
        </div>
        <div className="grid grid-cols-1 md:grid-cols-2 gap-2">
          {profiles.map((prof) => {
            const checked = draft.profiles.includes(prof.id);
            return (
              <label
                key={prof.id}
                className="flex items-start gap-2 rounded border p-2.5 text-xs cursor-pointer"
                style={{
                  borderColor: checked
                    ? "var(--cemp-accent)"
                    : "var(--cemp-border)",
                  backgroundColor: checked
                    ? "var(--cemp-accent-soft)"
                    : "transparent",
                }}
              >
                <input
                  type="checkbox"
                  checked={checked}
                  onChange={() => toggleProfile(prof.id)}
                  className="mt-0.5"
                />
                <div>
                  <div className="font-semibold">
                    {prof.label}{" "}
                    <span
                      className="font-mono-code font-normal"
                      style={{ color: "var(--cemp-text-muted)" }}
                    >
                      ({prof.id})
                    </span>
                  </div>
                  <div style={{ color: "var(--cemp-text-secondary)" }}>
                    {prof.description}
                  </div>
                </div>
              </label>
            );
          })}
        </div>
      </section>

      {/* Transport & Agent Preferences */}
      <section
        className="rounded-md border p-4 space-y-3"
        style={{
          backgroundColor: "var(--cemp-surface)",
          borderColor: "var(--cemp-border)",
        }}
      >
        <h2 className="text-sm font-semibold">Transport & Agent Integration</h2>
        <div className="grid grid-cols-1 md:grid-cols-2 gap-3 text-xs">
          <label className="space-y-1">
            <span style={{ color: "var(--cemp-text-muted)" }}>
              Managed Server Transport
            </span>
            <select
              aria-label="Managed server transport"
              value={draft.transport_mode}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  transport_mode: e.target.value as DesktopSettings["transport_mode"],
                })
              }
              className="w-full rounded border px-2.5 py-1.5 outline-none"
              style={{
                backgroundColor: "var(--cemp-surface-muted)",
                borderColor: "var(--cemp-border-strong)",
                color: "var(--cemp-text)",
              }}
            >
              <option value="streamable_http">
                Streamable HTTP (127.0.0.1 loopback + Bearer auth)
              </option>
              <option value="stdio">STDIO (direct client launch)</option>
            </select>
          </label>

          <label className="space-y-1">
            <span style={{ color: "var(--cemp-text-muted)" }}>
              Agent MCP Server Name
            </span>
            <input
              type="text"
              value={draft.agent_server_name}
              onChange={(e) =>
                setDraft({ ...draft, agent_server_name: e.target.value })
              }
              className="font-mono-code w-full rounded border px-2.5 py-1.5 outline-none"
              style={{
                backgroundColor: "var(--cemp-surface-muted)",
                borderColor: "var(--cemp-border-strong)",
                color: "var(--cemp-text)",
              }}
            />
          </label>

          <div className="space-y-1.5">
            <label className="inline-flex items-center gap-2 cursor-pointer">
              <input
                type="checkbox"
                checked={draft.auto_port}
                onChange={(e) =>
                  setDraft({ ...draft, auto_port: e.target.checked })
                }
              />
              <span>Automatic ephemeral port allocation (recommended)</span>
            </label>
            {!draft.auto_port && (
              <input
                type="number"
                min={1024}
                max={65535}
                aria-label="HTTP server port"
                value={draft.http_port}
                onChange={(e) =>
                  setDraft({
                    ...draft,
                    http_port: Number.parseInt(e.target.value || "0", 10),
                  })
                }
                className="font-mono-code w-full rounded border px-2.5 py-1.5 outline-none"
                style={{
                  backgroundColor: "var(--cemp-surface-muted)",
                  borderColor: "var(--cemp-border-strong)",
                  color: "var(--cemp-text)",
                }}
              />
            )}
          </div>

          <label className="space-y-1">
            <span style={{ color: "var(--cemp-text-muted)" }}>
              Default Agent Config Scope
            </span>
            <select
              value={draft.default_agent_scope}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  default_agent_scope: e.target.value as DesktopSettings["default_agent_scope"],
                })
              }
              className="w-full rounded border px-2.5 py-1.5 outline-none"
              style={{
                backgroundColor: "var(--cemp-surface-muted)",
                borderColor: "var(--cemp-border-strong)",
                color: "var(--cemp-text)",
              }}
            >
              <option value="global">Global (all workspaces)</option>
              <option value="workspace">Workspace-only</option>
            </select>
          </label>
        </div>
      </section>

      {/* Appearance, Localization & Paths */}
      <section
        className="rounded-md border p-4 space-y-3 text-xs"
        style={{
          backgroundColor: "var(--cemp-surface)",
          borderColor: "var(--cemp-border)",
        }}
      >
        <h2 className="text-sm font-semibold">Application, Theme & Directories</h2>
        <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
          <label className="space-y-1">
            <span style={{ color: "var(--cemp-text-muted)" }}>Theme</span>
            <select
              value={draft.theme}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  theme: e.target.value as DesktopSettings["theme"],
                })
              }
              className="w-full rounded border px-2.5 py-1.5 outline-none"
              style={{
                backgroundColor: "var(--cemp-surface-muted)",
                borderColor: "var(--cemp-border-strong)",
                color: "var(--cemp-text)",
              }}
            >
              <option value="dark">Dark</option>
              <option value="light">Light</option>
              <option value="system">System</option>
            </select>
          </label>

          <label className="space-y-1">
            <span style={{ color: "var(--cemp-text-muted)" }}>
              Language (i18n-ready)
            </span>
            <select
              value={draft.language}
              onChange={(e) => setDraft({ ...draft, language: e.target.value })}
              className="w-full rounded border px-2.5 py-1.5 outline-none"
              style={{
                backgroundColor: "var(--cemp-surface-muted)",
                borderColor: "var(--cemp-border-strong)",
                color: "var(--cemp-text)",
              }}
            >
              <option value="en">English (en)</option>
            </select>
          </label>
        </div>

        <label className="inline-flex items-center gap-2 cursor-pointer pt-1">
          <input
            type="checkbox"
            checked={draft.autostart}
            onChange={(e) => setDraft({ ...draft, autostart: e.target.checked })}
          />
          <span>Start managed server automatically on launch (disabled by default)</span>
        </label>

        {appInfo && (
          <div
            className="mt-2 space-y-1.5 rounded border p-3"
            style={{
              backgroundColor: "var(--cemp-surface-muted)",
              borderColor: "var(--cemp-border)",
            }}
          >
            <div className="flex justify-between">
              <span style={{ color: "var(--cemp-text-muted)" }}>App / CEMP Version</span>
              <span className="font-mono-code">
                v{appInfo.app_version} / cemp-mcp v{appInfo.cemp_version} ({appInfo.os}/{appInfo.arch})
              </span>
            </div>
            <div className="flex justify-between gap-4">
              <span style={{ color: "var(--cemp-text-muted)" }}>Config Directory</span>
              <span className="font-mono-code truncate">{appInfo.config_dir}</span>
            </div>
            <div className="flex justify-between gap-4">
              <span style={{ color: "var(--cemp-text-muted)" }}>Log Directory</span>
              <span className="font-mono-code truncate">{appInfo.log_dir}</span>
            </div>
            <div className="pt-1">
              <button
                type="button"
                onClick={onOpenConfigDir}
                className="inline-flex items-center gap-1.5 rounded border px-2.5 py-1 text-xs font-medium hover:opacity-80"
                style={{
                  borderColor: "var(--cemp-border-strong)",
                  color: "var(--cemp-text)",
                }}
              >
                <FolderOpen className="h-3.5 w-3.5" />
                Open Configuration Directory
              </button>
            </div>
          </div>
        )}
      </section>
    </form>
  );
};
