import React, { useEffect, useState } from "react";
import { version } from "../../package.json";
import {
  Check,
  CheckCircle2,
  Circle,
  ClipboardCopy,
  FileText,
  Folder,
  FolderOpen,
  Globe,
  Layers,
  RefreshCw,
  RotateCw,
  Server,
  Settings2,
  SlidersHorizontal,
} from "lucide-react";
import type { AppLanguage, TranslationDict } from "../i18n/translations";
import type {
  AppInfoResponse,
  DesktopSettings,
  ProfileOptionInfo,
  SupportSummaryResponse,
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
  onRevealBlenderAddon: () => void;
  onOpenLogDir: () => void;
  onGetSupportSummary: () => Promise<SupportSummaryResponse>;
  onDirtyChange: (dirty: boolean) => void;
  controllerRef: React.MutableRefObject<{ save: () => Promise<boolean> } | null>;
  t: TranslationDict;
  lang: AppLanguage;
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
  onRevealBlenderAddon,
  onOpenLogDir,
  onGetSupportSummary,
  onDirtyChange,
  controllerRef,
  t,
}) => {
  const [draft, setDraft] = useState<DesktopSettings | null>(settings);
  const [saving, setSaving] = useState(false);
  const [savedFlash, setSavedFlash] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [updateNote, setUpdateNote] = useState<string | null>(null);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [supportSummary, setSupportSummary] = useState<string | null>(null);
  const [copyingSummary, setCopyingSummary] = useState(false);
  const [copiedSummary, setCopiedSummary] = useState(false);

  useEffect(() => {
    setDraft(settings);
  }, [settings]);

  const dirty =
    !!draft &&
    !!settings &&
    (draft.workspace_path !== settings.workspace_path ||
      draft.language !== settings.language ||
      [...draft.profiles].sort().join(",") !==
        [...settings.profiles].sort().join(","));

  useEffect(() => {
    onDirtyChange(dirty);
  }, [dirty, onDirtyChange]);

  useEffect(() => () => onDirtyChange(false), [onDirtyChange]);

  const performSave = async (): Promise<boolean> => {
    if (!draft) return false;
    setErrorMsg(null);
    if (!draft.workspace_path.trim()) {
      setErrorMsg(t.settings.emptyWorkspaceError);
      return false;
    }
    setSaving(true);
    try {
      await onSaveSettings({ ...draft, theme: "dark" });
      setSavedFlash(true);
      setTimeout(() => setSavedFlash(false), 1600);
      return true;
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
      return false;
    } finally {
      setSaving(false);
    }
  };

  useEffect(() => {
    controllerRef.current = { save: performSave };
  });

  if (!draft) {
    return (
      <div className="p-4 text-xs" style={{ color: "var(--outline)" }}>
        {t.settings.loading}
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
    await performSave();
  };

  const handleCheckUpdate = async () => {
    setCheckingUpdate(true);
    setUpdateNote(null);
    try {
      const res = await onCheckForUpdate();
      if (res.available) {
        onOpenUpdateDialog(res);
      } else if (
        res.feed_status === "auth_required" ||
        res.feed_status === "feed_inaccessible"
      ) {
        setUpdateNote(t.settings.feedInaccessibleUpdates);
      } else if (res.offline) {
        setUpdateNote(t.settings.offlineUpdates);
      } else {
        setUpdateNote(t.settings.upToDate);
      }
    } catch {
      setUpdateNote(t.settings.offlineUpdates);
    } finally {
      setCheckingUpdate(false);
    }
  };

  const handleCopySupportSummary = async () => {
    setCopyingSummary(true);
    try {
      const res = await onGetSupportSummary();
      setSupportSummary(res.redacted_text);
      if (navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(res.redacted_text);
      }
      setCopiedSummary(true);
      setTimeout(() => setCopiedSummary(false), 1800);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setCopyingSummary(false);
    }
  };

  return (
    <form
      onSubmit={(e) => void handleSubmit(e)}
      className="flex flex-1 flex-col gap-3.5 pb-6 screen-enter"
    >
      {/* Header */}
      <div className="flex items-center justify-between pt-1">
        <div className="flex items-center gap-2.5">
          <div
            className="w-8 h-8 rounded-lg flex items-center justify-center"
            style={{
              backgroundColor: "var(--surface-high)",
              color: "var(--primary)",
            }}
          >
            <SlidersHorizontal className="w-4 h-4" />
          </div>
          <h1
            className="text-lg font-semibold tracking-tight"
            style={{ color: "var(--on-surface)" }}
          >
            {t.settings.title}
          </h1>
        </div>

        <button
          type="submit"
          disabled={saving}
          className="px-3 py-1.5 rounded-lg font-mono-num text-xs font-semibold flex items-center gap-1.5 transition-all active:scale-95 disabled:opacity-60 cursor-pointer"
          style={{
            backgroundColor: savedFlash ? "var(--tertiary)" : "var(--primary)",
            color: savedFlash ? "var(--on-tertiary)" : "var(--on-primary)",
          }}
        >
          <Check className="w-3.5 h-3.5" />
          <span>
            {saving
              ? t.settings.savingBtn
              : savedFlash
                ? t.settings.savedFeedback
                : t.settings.saveBtn}
          </span>
        </button>
      </div>

      {errorMsg && (
        <div
          className="rounded-lg px-3 py-2 text-xs"
          style={{
            backgroundColor: "var(--error-container)",
            color: "#ffdad6",
          }}
        >
          {errorMsg}
        </div>
      )}

      {/* 1. Workspace Folder */}
      <div
        className="flex flex-col gap-2 p-3 rounded-xl"
        style={{ backgroundColor: "var(--surface-card)" }}
      >
        <div className="flex items-center justify-between">
          <div
            className="flex items-center gap-1.5 micro-label font-semibold"
            style={{ color: "var(--on-surface-variant)" }}
          >
            <FolderOpen
              className="w-3.5 h-3.5"
              style={{ color: "var(--primary)" }}
            />
            <span>{t.settings.workspaceTitle}</span>
          </div>
          <span
            className="font-mono-num text-[11px] flex items-center gap-1"
            style={{ color: "var(--primary)" }}
          >
            <span
              className="w-1.5 h-1.5 rounded-full pulse-dot"
              style={{ backgroundColor: "var(--primary)" }}
            />
            {t.settings.workspaceWatched}
          </span>
        </div>

        <div
          className="flex items-center gap-2 px-2.5 py-1.5 rounded-lg"
          style={{ backgroundColor: "var(--surface-lowest)" }}
        >
          <input
            id="workspace-input"
            aria-label={t.settings.workspaceTitle}
            type="text"
            value={draft.workspace_path}
            onChange={(e) =>
              setDraft({ ...draft, workspace_path: e.target.value })
            }
            className="font-mono-num flex-1 min-w-0 bg-transparent text-xs outline-none"
            style={{ color: "var(--on-surface)" }}
          />
          <button
            type="button"
            onClick={() => void handleBrowse()}
            className="px-2.5 py-1 rounded font-mono-num text-[11px] flex items-center gap-1 shrink-0 transition-colors cursor-pointer"
            style={{
              backgroundColor: "var(--surface-high)",
              color: "var(--on-surface)",
            }}
          >
            <Folder className="w-3.5 h-3.5" />
            <span>{t.settings.browseBtn}</span>
          </button>
        </div>
      </div>

      {/* 2. Modules / Profiles */}
      <div
        className="flex flex-col gap-2 p-3 rounded-xl"
        style={{ backgroundColor: "var(--surface-card)" }}
      >
        <div className="flex items-center justify-between">
          <div
            className="flex items-center gap-1.5 micro-label font-semibold"
            style={{ color: "var(--on-surface-variant)" }}
          >
            <Layers
              className="w-3.5 h-3.5"
              style={{ color: "var(--primary)" }}
            />
            <span>{t.settings.modulesTitle}</span>
          </div>
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={() =>
                setDraft({
                  ...draft,
                  profiles: profiles.some((p) => p.focused_default)
                    ? profiles.filter((p) => p.focused_default).map((p) => p.id)
                    : ["core"],
                })
              }
              className="px-2 py-0.5 rounded font-mono-num text-[10px] font-medium cursor-pointer"
              style={{
                backgroundColor:
                  draft.profiles.length === 1 && draft.profiles[0] === "core"
                    ? "var(--primary)"
                    : "var(--surface-high)",
                color:
                  draft.profiles.length === 1 && draft.profiles[0] === "core"
                    ? "var(--on-primary)"
                    : "var(--on-surface-variant)",
              }}
            >
              Focused
            </button>
            <button
              type="button"
              onClick={() =>
                setDraft({
                  ...draft,
                  profiles: profiles.map((p) => p.id),
                })
              }
              className="px-2 py-0.5 rounded font-mono-num text-[10px] font-medium cursor-pointer"
              style={{
                backgroundColor:
                  profiles.length > 0 && draft.profiles.length === profiles.length
                    ? "var(--primary)"
                    : "var(--surface-high)",
                color:
                  profiles.length > 0 && draft.profiles.length === profiles.length
                    ? "var(--on-primary)"
                    : "var(--on-surface-variant)",
              }}
            >
              All ({profiles.length})
            </button>
            <span
              className="font-mono-num text-[11px]"
              style={{ color: "var(--on-surface-variant)" }}
            >
              {draft.profiles.length}/{profiles.length}
            </span>
          </div>
        </div>

        <div className="grid grid-cols-2 gap-2">
          {profiles.map((p) => {
            const active = draft.profiles.includes(p.id);
            return (
              <button
                key={p.id}
                type="button"
                onClick={() => toggleProfile(p.id)}
                title={p.description}
                className="flex items-center justify-between px-3 py-2 rounded-lg transition-all active:scale-95 cursor-pointer"
                style={{
                  backgroundColor: "var(--surface-high)",
                  opacity: active ? 1 : 0.55,
                }}
              >
                <span
                  className="font-mono-num text-xs truncate"
                  style={{ color: "var(--on-surface)" }}
                >
                  {p.id}
                  {typeof p.tool_count === "number" ? ` (${p.tool_count})` : ""}
                </span>
                {active ? (
                  <CheckCircle2
                    className="w-4 h-4 shrink-0"
                    style={{ color: "var(--primary)" }}
                  />
                ) : (
                  <Circle
                    className="w-4 h-4 shrink-0"
                    style={{ color: "var(--outline)" }}
                  />
                )}
              </button>
            );
          })}
        </div>
        {appInfo?.blender_addon_bundled && (
          <div className="flex items-center justify-between gap-2">
            <span className="text-[11px] text-[var(--on-surface-variant)]">
              {t.settings.blenderAddonHint}
            </span>
            <button
              type="button"
              onClick={onRevealBlenderAddon}
              className="shrink-0 rounded-lg bg-[var(--surface-high)] px-2.5 py-1.5 text-[11px] font-medium cursor-pointer"
            >
              {t.settings.revealBlenderAddon}
            </button>
          </div>
        )}
      </div>

      {/* 3. Language (Dark-only per Stitch design) */}
      <div
        className="flex flex-col gap-2.5 p-3 rounded-xl"
        style={{ backgroundColor: "var(--surface-card)" }}
      >
        <div
          className="flex items-center gap-1.5 micro-label font-semibold"
          style={{ color: "var(--on-surface-variant)" }}
        >
          <Globe className="w-3.5 h-3.5" style={{ color: "var(--primary)" }} />
          <span>{t.settings.languageTitle}</span>
        </div>

        <div className="flex items-center justify-between">
          <span className="text-xs" style={{ color: "var(--on-surface)" }}>
            {t.settings.languageLabel}
          </span>
          <div
            className="inline-flex p-0.5 rounded-lg gap-1"
            style={{ backgroundColor: "var(--surface-lowest)" }}
          >
            {(
              [
                { id: "tr", label: "Türkçe" },
                { id: "en", label: "English" },
              ] as const
            ).map((opt) => {
              const active = (draft.language === "tr" ? "tr" : "en") === opt.id;
              return (
                <button
                  key={opt.id}
                  type="button"
                  onClick={() => setDraft({ ...draft, language: opt.id })}
                  className="px-3 py-1 rounded-md font-mono-num text-[11px] font-medium transition-all cursor-pointer"
                  style={{
                    backgroundColor: active ? "var(--primary)" : "transparent",
                    color: active
                      ? "var(--on-primary)"
                      : "var(--on-surface-variant)",
                  }}
                >
                  {opt.label}
                </button>
              );
            })}
          </div>
        </div>
      </div>

      {/* 4. Server & System */}
      <div
        className="flex flex-col gap-2.5 p-3 rounded-xl"
        style={{ backgroundColor: "var(--surface-card)" }}
      >
        <div className="flex items-center justify-between">
          <div
            className="flex items-center gap-1.5 micro-label font-semibold"
            style={{ color: "var(--on-surface-variant)" }}
          >
            <Server
              className="w-3.5 h-3.5"
              style={{ color: "var(--primary)" }}
            />
            <span>{t.settings.serverSystemTitle}</span>
          </div>
          <span
            className="font-mono-num text-[11px]"
            style={{ color: "var(--primary)" }}
          >
            Port {draft.http_port}
          </span>
        </div>

        <div
          className="flex items-center justify-between px-2.5 py-1.5 rounded-lg font-mono-num text-[11px]"
          style={{
            backgroundColor: "var(--surface-lowest)",
            color: "var(--on-surface-variant)",
          }}
        >
          <span>
            {appInfo?.app_name ?? "Civil Engineering MCP Platform"} v{appInfo?.app_version ?? version}
          </span>
          <span
            className="flex items-center gap-1 font-medium"
            style={{ color: "var(--primary)" }}
          >
            <span
              className="w-1.5 h-1.5 rounded-full"
              style={{ backgroundColor: "var(--primary)" }}
            />
            cemp-mcp v{appInfo?.cemp_version ?? "0.1.0"}
          </span>
        </div>

        {updateNote && (
          <div
            className="font-mono-num text-[11px] px-1"
            style={{ color: "var(--on-surface-variant)" }}
          >
            {updateNote}
          </div>
        )}

        <div className="grid grid-cols-2 gap-2">
          <button
            type="button"
            onClick={() => void onRestartServer()}
            className="px-3 py-2 rounded-lg font-mono-num text-[11px] font-medium flex items-center justify-center gap-1.5 transition-colors active:scale-95 cursor-pointer"
            style={{
              backgroundColor: "var(--surface-high)",
              color: "var(--on-surface)",
            }}
          >
            <RotateCw
              className="w-3.5 h-3.5"
              style={{ color: "var(--primary)" }}
            />
            <span>{t.settings.restartBtn}</span>
          </button>

          <button
            type="button"
            disabled={checkingUpdate}
            onClick={() => void handleCheckUpdate()}
            className="px-3 py-2 rounded-lg font-mono-num text-[11px] font-medium flex items-center justify-center gap-1.5 transition-colors active:scale-95 disabled:opacity-55 cursor-pointer"
            style={{
              backgroundColor: "var(--surface-high)",
              color: "var(--on-surface)",
            }}
          >
            <RefreshCw
              className={`w-3.5 h-3.5 ${checkingUpdate ? "animate-spin" : ""}`}
              style={{ color: "var(--secondary)" }}
            />
            <span>
              {checkingUpdate
                ? t.settings.checkingUpdates
                : t.settings.updatesBtn}
            </span>
          </button>

          <button
            type="button"
            onClick={onOpenLogDir}
            className="px-3 py-2 rounded-lg font-mono-num text-[11px] font-medium flex items-center justify-center gap-1.5 transition-colors active:scale-95 cursor-pointer"
            style={{
              backgroundColor: "var(--surface-high)",
              color: "var(--on-surface-variant)",
            }}
          >
            <FileText className="w-3.5 h-3.5" />
            <span>{t.settings.logsBtn}</span>
          </button>

          <button
            type="button"
            onClick={onOpenConfigDir}
            className="px-3 py-2 rounded-lg font-mono-num text-[11px] font-medium flex items-center justify-center gap-1.5 transition-colors active:scale-95 cursor-pointer"
            style={{
              backgroundColor: "var(--surface-high)",
              color: "var(--on-surface-variant)",
            }}
          >
            <Settings2 className="w-3.5 h-3.5" />
            <span>{t.settings.configBtn}</span>
          </button>
        </div>

        <button
          type="button"
          disabled={copyingSummary}
          onClick={() => void handleCopySupportSummary()}
          className="w-full px-3 py-2 rounded-lg font-mono-num text-[11px] font-medium flex items-center justify-center gap-1.5 transition-colors active:scale-95 disabled:opacity-60 cursor-pointer"
          style={{
            backgroundColor: copiedSummary
              ? "var(--tertiary)"
              : "var(--surface-high)",
            color: copiedSummary ? "var(--on-tertiary)" : "var(--on-surface)",
          }}
        >
          {copiedSummary ? (
            <Check className="w-3.5 h-3.5" />
          ) : (
            <ClipboardCopy
              className="w-3.5 h-3.5"
              style={{ color: "var(--primary)" }}
            />
          )}
          <span>
            {copiedSummary
              ? t.settings.supportSummaryCopied
              : t.settings.supportSummaryBtn}
          </span>
        </button>

        {supportSummary && (
          <pre
            aria-label="Redacted support summary"
            className="mt-1 p-2.5 rounded-lg font-mono-num text-[10px] leading-relaxed overflow-x-auto max-h-40 whitespace-pre-wrap break-all"
            style={{
              backgroundColor: "var(--surface-lowest)",
              color: "var(--on-surface-variant)",
            }}
          >
            {supportSummary}
          </pre>
        )}
      </div>
    </form>
  );
};
