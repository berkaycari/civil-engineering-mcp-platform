import React, { useEffect, useState } from "react";
import { Terminal } from "lucide-react";
import type { TranslationDict } from "../i18n/translations";

interface ConfirmDialogProps {
  open: boolean;
  mode: "connect" | "disconnect";
  agentName: string;
  targetPath: string;
  examplePath?: string | null;
  onBrowseTargetPath?: (currentPath: string) => Promise<string | null>;
  onCancel: () => void;
  onConfirm: (targetPathOverride?: string) => void;
  t: TranslationDict;
}

export const ConfirmDialog: React.FC<ConfirmDialogProps> = ({
  open,
  mode,
  agentName,
  targetPath,
  examplePath,
  onBrowseTargetPath,
  onCancel,
  onConfirm,
  t,
}) => {
  const [editedPath, setEditedPath] = useState(targetPath);

  useEffect(() => {
    if (open) {
      setEditedPath(targetPath === "—" ? "" : targetPath);
    }
  }, [open, targetPath]);

  if (!open) return null;

  const isDisconnect = mode === "disconnect";
  const trimmedPath = editedPath.trim();

  const handleBrowse = async () => {
    if (!onBrowseTargetPath) return;
    const picked = await onBrowseTargetPath(trimmedPath || examplePath || "");
    if (picked) {
      setEditedPath(picked);
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center p-4 screen-enter"
      style={{ backgroundColor: "rgba(11, 14, 22, 0.76)" }}
      role="dialog"
      aria-modal="true"
      aria-label={isDisconnect ? t.confirm.disconnectTitle : t.confirm.connectTitle}
    >
      <div
        className="w-full max-w-[380px] rounded-xl p-4 space-y-3 shadow-2xl"
        style={{
          backgroundColor: "var(--surface-card)",
          border: "1px solid rgba(70, 69, 85, 0.55)",
        }}
      >
        <div className="space-y-0.5">
          <div
            className="micro-label font-semibold"
            style={{ color: isDisconnect ? "var(--error)" : "var(--primary)" }}
          >
            {agentName}
          </div>
          <h2
            className="text-sm font-semibold"
            style={{ color: "var(--on-surface)" }}
          >
            {isDisconnect ? t.confirm.disconnectTitle : t.confirm.connectTitle}
          </h2>
        </div>

        <div className="space-y-1.5">
          <div className="micro-label" style={{ color: "var(--outline)" }}>
            {t.confirm.targetLabel}
          </div>
          <div className="flex items-center gap-1.5">
            <input
              type="text"
              value={editedPath}
              onChange={(e) => setEditedPath(e.target.value)}
              placeholder={examplePath ?? ""}
              aria-label={t.confirm.targetLabel}
              className="flex-1 min-w-0 font-mono-num text-[11px] rounded-lg px-2.5 py-2 outline-none"
              style={{
                backgroundColor: "var(--surface-lowest)",
                color: "var(--on-surface)",
                border: "1px solid rgba(70, 69, 85, 0.55)",
              }}
            />
            {onBrowseTargetPath && (
              <button
                type="button"
                onClick={() => void handleBrowse()}
                title={t.confirm.browseConfigPath}
                aria-label={t.confirm.browseConfigPath}
                className="px-2.5 py-2 rounded-lg font-mono-num text-xs font-semibold shrink-0 transition-colors active:scale-95 cursor-pointer"
                style={{
                  backgroundColor: "var(--surface-high)",
                  color: "var(--on-surface)",
                  border: "1px solid rgba(70, 69, 85, 0.55)",
                }}
              >
                ...
              </button>
            )}
          </div>
          {examplePath && (
            <div
              className="font-mono-num text-[10px] break-all leading-snug"
              style={{ color: "var(--outline)" }}
            >
              {t.confirm.examplePathLabel}: {examplePath}
            </div>
          )}
        </div>

        {/* Reassuring action / terminal notice */}
        <div
          className="rounded-lg p-2.5 flex items-start gap-2"
          style={{
            backgroundColor: "var(--surface-low)",
            border: "1px solid rgba(195, 192, 255, 0.16)",
          }}
        >
          <Terminal
            className="w-4 h-4 shrink-0 mt-0.5"
            style={{ color: "var(--primary)" }}
          />
          <div className="space-y-0.5 text-[11px] leading-snug">
            <div
              className="font-semibold"
              style={{ color: "var(--on-surface)" }}
            >
              {t.confirm.terminalNoticeTitle}
            </div>
            <p style={{ color: "var(--on-surface-variant)" }}>
              {isDisconnect
                ? t.confirm.terminalNoticeDisconnect
                : t.confirm.terminalNoticeConnect}
            </p>
          </div>
        </div>

        <p
          className="text-[11px] leading-snug"
          style={{ color: "var(--outline)" }}
        >
          {t.confirm.backupNotice}
        </p>

        <div className="flex items-center justify-end gap-2 pt-1">
          <button
            type="button"
            onClick={onCancel}
            className="px-3 py-1.5 rounded-lg text-xs font-medium transition-colors active:scale-95 cursor-pointer"
            style={{
              backgroundColor: "var(--surface-high)",
              color: "var(--on-surface)",
            }}
          >
            {t.confirm.cancelBtn}
          </button>
          <button
            type="button"
            disabled={trimmedPath.length === 0}
            onClick={() => onConfirm(trimmedPath)}
            className="px-3.5 py-1.5 rounded-lg text-xs font-semibold transition-all active:scale-95 disabled:opacity-45 cursor-pointer"
            style={{
              backgroundColor: isDisconnect
                ? "var(--error-container)"
                : "var(--primary)",
              color: isDisconnect ? "#ffdad6" : "var(--on-primary)",
            }}
          >
            {isDisconnect
              ? t.confirm.disconnectConfirmBtn
              : t.confirm.connectConfirmBtn}
          </button>
        </div>
      </div>
    </div>
  );
};
