import React, { useEffect, useState } from "react";
import type {
  AppInfoResponse,
  DesktopSettings,
  ProfileOptionInfo,
  UpdateCheckResult,
} from "../types/cemp";

interface SettingsScreenProps {
  settings: DesktopSettings | null;
  appInfo: AppInfoResponse | null;
  profiles: ProfileOptionInfo[];
  onPickWorkspace: () => Promise<string | null>;
  onSaveSettings: (updated: DesktopSettings) => Promise<void>;
  onRestartServer: () => Promise<void>;
  onCheckForUpdate: () => Promise<UpdateCheckResult>;
  onOpenUpdateDialog: (res: UpdateCheckResult) => void;
  onOpenConfigDir: () => void;
  onOpenLogDir: () => void;
}

export const SettingsScreen: React.FC<SettingsScreenProps> = ({
  settings,
  appInfo,
  profiles,
  onPickWorkspace,
  onSaveSettings,
  onRestartServer,
  onCheckForUpdate,
  onOpenUpdateDialog,
  onOpenConfigDir,
  onOpenLogDir,
}) => {
  const [draft, setDraft] = useState<DesktopSettings | null>(settings);
  const [saving, setSaving] = useState(false);
  const [feedback, setFeedback] = useState<{
    ok: boolean;
    text: string;
  } | null>(null);
  const [updateNote, setUpdateNote] = useState<string | null>(null);
  const [checkingUpdate, setCheckingUpdate] = useState(false);

  useEffect(() => {
    setDraft(settings);
  }, [settings]);

  if (!draft) {
    return (
      <div className="p-4 text-xs" style={{ color: "var(--ink-muted)" }}>
        Loading settings…
      </div>
    );
  }

  const toggleProfile = (id: string) => {
    const exists = draft.profiles.includes(id);
    if (exists && draft.profiles.length <= 1) return;
    const next = exists
      ? draft.profiles.filter((p) => p !== id)
      : [...draft.profiles, id];
    setDraft({ ...draft, profiles: next });
  };

  const handleBrowse = async () => {
    const picked = await onPickWorkspace();
    if (picked) setDraft({ ...draft, workspace_path: picked });
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setFeedback(null);
    if (!draft.workspace_path.trim()) {
      setFeedback({ ok: false, text: "Workspace path cannot be empty." });
      return;
    }
    setSaving(true);
    try {
      await onSaveSettings(draft);
      setFeedback({ ok: true, text: "Saved." });
    } catch (err) {
      setFeedback({
        ok: false,
        text: err instanceof Error ? err.message : String(err),
      });
    } finally {
      setSaving(false);
    }
  };

  const handleCheckUpdate = async () => {
    setCheckingUpdate(true);
    setUpdateNote(null);
    try {
      const res = await onCheckForUpdate();
      if (res.available) {
        onOpenUpdateDialog(res);
      } else if (res.offline) {
        setUpdateNote("Offline — couldn't check");
      } else {
        setUpdateNote("Up to date");
      }
    } catch {
      setUpdateNote("Offline — couldn't check");
    } finally {
      setCheckingUpdate(false);
    }
  };

  return (
    <form
      onSubmit={(e) => void handleSubmit(e)}
      className="flex flex-1 flex-col min-h-0 overflow-y-auto"
    >
      <div
        className="px-4 py-2.5 border-b flex items-center justify-between"
        style={{ borderColor: "var(--rule)", backgroundColor: "var(--paper-2)" }}
      >
        <span className="micro-label font-semibold">Settings</span>
        <button
          type="submit"
          disabled={saving}
          className="border px-3 py-1 text-xs font-semibold disabled:opacity-50"
          style={{
            backgroundColor: "var(--accent)",
            borderColor: "var(--accent)",
            borderRadius: "2px",
            color: "var(--paper)",
          }}
        >
          {saving ? "Saving…" : "Save"}
        </button>
      </div>

      {feedback && (
        <div
          className="px-4 py-2 border-b text-xs"
          style={{
            borderColor: "var(--rule)",
            color: feedback.ok ? "var(--ok)" : "var(--danger)",
          }}
        >
          {feedback.text}
        </div>
      )}

      {/* Workspace */}
      <section className="px-4 py-3 border-b space-y-2" style={{ borderColor: "var(--rule)" }}>
        <label
          htmlFor="workspace-input"
          className="micro-label block"
          style={{ color: "var(--ink-muted)" }}
        >
          Workspace
        </label>
        <div className="flex gap-2">
          <input
            id="workspace-input"
            aria-label="Workspace path"
            type="text"
            value={draft.workspace_path}
            onChange={(e) =>
              setDraft({ ...draft, workspace_path: e.target.value })
            }
            className="font-mono-num flex-1 min-w-0 border px-2.5 py-1.5 text-xs outline-none"
            style={{
              backgroundColor: "var(--paper)",
              borderColor: "var(--rule)",
              borderRadius: "2px",
              color: "var(--ink)",
            }}
          />
          <button
            type="button"
            onClick={() => void handleBrowse()}
            className="border px-2.5 py-1.5 text-xs shrink-0"
            style={{
              borderColor: "var(--rule)",
              borderRadius: "2px",
              color: "var(--ink)",
            }}
          >
            Browse
          </button>
        </div>
      </section>

      {/* Profiles */}
      <section className="px-4 py-3 border-b space-y-2" style={{ borderColor: "var(--rule)" }}>
        <div className="micro-label" style={{ color: "var(--ink-muted)" }}>
          Profiles
        </div>
        <div className="flex flex-wrap gap-1.5">
          {profiles.map((p) => {
            const active = draft.profiles.includes(p.id);
            return (
              <button
                key={p.id}
                type="button"
                onClick={() => toggleProfile(p.id)}
                className="border px-2.5 py-1 text-[11px] font-mono-num"
                style={{
                  borderColor: active ? "var(--accent)" : "var(--rule)",
                  backgroundColor: active ? "var(--paper-2)" : "transparent",
                  borderRadius: "2px",
                  color: active ? "var(--accent)" : "var(--ink-muted)",
                }}
                title={p.description}
              >
                {p.id}
              </button>
            );
          })}
        </div>
      </section>

      {/* Theme */}
      <section
        className="px-4 py-3 border-b flex items-center justify-between"
        style={{ borderColor: "var(--rule)" }}
      >
        <span className="micro-label" style={{ color: "var(--ink-muted)" }}>
          Theme
        </span>
        <div
          className="inline-flex border"
          style={{ borderColor: "var(--rule)", borderRadius: "2px" }}
        >
          {(["light", "dark"] as const).map((t) => {
            const active = draft.theme === t;
            return (
              <button
                key={t}
                type="button"
                onClick={() => setDraft({ ...draft, theme: t })}
                className="px-3 py-1 text-xs capitalize"
                style={{
                  backgroundColor: active ? "var(--ink)" : "transparent",
                  color: active ? "var(--paper)" : "var(--ink-muted)",
                }}
              >
                {t}
              </button>
            );
          })}
        </div>
      </section>

      {/* Server & Updates */}
      <section className="px-4 py-3 border-b space-y-2.5" style={{ borderColor: "var(--rule)" }}>
        <div className="flex items-center justify-between">
          <span className="micro-label" style={{ color: "var(--ink-muted)" }}>
            Server
          </span>
          <button
            type="button"
            onClick={() => void onRestartServer()}
            className="text-xs underline"
            style={{ color: "var(--ink)" }}
          >
            Restart server
          </button>
        </div>

        <div className="flex items-center justify-between gap-2">
          <span className="micro-label" style={{ color: "var(--ink-muted)" }}>
            Updates
          </span>
          <div className="flex items-center gap-2">
            {updateNote && (
              <span
                className="font-mono-num text-[11px]"
                style={{ color: "var(--ink-muted)" }}
              >
                {updateNote}
              </span>
            )}
            <button
              type="button"
              disabled={checkingUpdate}
              onClick={() => void handleCheckUpdate()}
              className="text-xs underline disabled:opacity-50"
              style={{ color: "var(--ink)" }}
            >
              {checkingUpdate ? "Checking…" : "Check for updates"}
            </button>
          </div>
        </div>
      </section>

      {/* About & Folders */}
      <section className="px-4 py-3 space-y-2 text-xs">
        <div className="micro-label" style={{ color: "var(--ink-muted)" }}>
          About
        </div>
        <div className="font-mono-num text-[11px]" style={{ color: "var(--ink-muted)" }}>
          Desktop v{appInfo?.app_version ?? "0.1.0"} · cemp-mcp v
          {appInfo?.cemp_version ?? "0.1.0"} · Port {draft.http_port}
        </div>
        <div className="flex items-center gap-4 pt-1">
          <button
            type="button"
            onClick={onOpenLogDir}
            className="text-xs underline"
            style={{ color: "var(--ink)" }}
          >
            Open logs folder
          </button>
          <button
            type="button"
            onClick={onOpenConfigDir}
            className="text-xs underline"
            style={{ color: "var(--ink)" }}
          >
            Open config folder
          </button>
        </div>
      </section>
    </form>
  );
};
