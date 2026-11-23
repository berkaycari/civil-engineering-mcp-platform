import React, { useEffect, useState } from "react";
import type { TranslationDict } from "../i18n/translations";
import type { UpdateCheckResult, UpdateProgressEvent } from "../types/cemp";

interface UpdateDialogProps {
  update: UpdateCheckResult | null;
  onLater: () => void;
  onInstall: () => Promise<void>;
  onSubscribeProgress: (
    cb: (progress: UpdateProgressEvent) => void
  ) => Promise<() => void>;
  t: TranslationDict;
}

export const UpdateDialog: React.FC<UpdateDialogProps> = ({
  update,
  onLater,
  onInstall,
  onSubscribeProgress,
  t,
}) => {
  const [installing, setInstalling] = useState(false);
  const [progress, setProgress] = useState<UpdateProgressEvent | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!update || !update.available) {
      setInstalling(false);
      setProgress(null);
      setError(null);
      return;
    }
    let unlisten: (() => void) | undefined;
    void onSubscribeProgress((ev) => setProgress(ev))
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});
    return () => {
      if (unlisten) unlisten();
    };
  }, [update, onSubscribeProgress]);

  if (!update || !update.available) return null;

  const pct =
    progress && progress.total && progress.total > 0
      ? Math.min(100, Math.round((progress.downloaded / progress.total) * 100))
      : null;

  const handleUpdateNow = async () => {
    setInstalling(true);
    setError(null);
    setProgress(null);
    try {
      await onInstall();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      setInstalling(false);
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-end justify-center screen-enter"
      style={{ backgroundColor: "rgba(11, 14, 22, 0.78)" }}
      role="dialog"
      aria-modal="true"
      aria-label={t.update.title}
    >
      <div
        className="w-full max-w-[520px] rounded-t-xl p-4 space-y-3 shadow-2xl"
        style={{
          backgroundColor: "var(--surface-card)",
          borderTop: "1px solid rgba(70, 69, 85, 0.55)",
        }}
      >
        <div className="space-y-1">
          <div className="micro-label" style={{ color: "var(--tertiary)" }}>
            {t.update.badge}
          </div>
          <h2
            className="text-sm font-semibold"
            style={{ color: "var(--on-surface)" }}
          >
            {t.update.title}
          </h2>
          <div
            className="font-mono-num text-xs"
            style={{ color: "var(--on-surface-variant)" }}
          >
            v{update.current_version} → v{update.latest_version ?? "latest"}
          </div>
        </div>

        {update.notes && (
          <div
            className="max-h-28 overflow-y-auto rounded-lg p-2.5 text-xs whitespace-pre-wrap leading-relaxed"
            style={{
              backgroundColor: "var(--surface-lowest)",
              color: "var(--on-surface)",
            }}
          >
            {update.notes}
          </div>
        )}

        <p className="text-[11px]" style={{ color: "var(--outline)" }}>
          {t.update.serverStopNote}
        </p>

        {installing && (
          <div
            className="font-mono-num text-xs"
            style={{ color: "var(--tertiary)" }}
          >
            {pct !== null
              ? `${t.update.downloadingPct} ${pct}%`
              : t.update.downloadingGeneric}
          </div>
        )}

        {error && (
          <div
            className="rounded-lg p-2 text-xs"
            style={{
              backgroundColor: "var(--error-container)",
              color: "#ffdad6",
            }}
          >
            {error}
          </div>
        )}

        <div className="flex items-center justify-end gap-2 pt-1">
          <button
            type="button"
            disabled={installing}
            onClick={onLater}
            className="px-3 py-1.5 rounded-lg text-xs font-medium disabled:opacity-50 cursor-pointer"
            style={{
              backgroundColor: "var(--surface-high)",
              color: "var(--on-surface)",
            }}
          >
            {t.update.laterBtn}
          </button>
          <button
            type="button"
            disabled={installing}
            onClick={() => void handleUpdateNow()}
            className="px-3.5 py-1.5 rounded-lg text-xs font-semibold disabled:opacity-50 cursor-pointer"
            style={{
              backgroundColor: "var(--primary)",
              color: "var(--on-primary)",
            }}
          >
            {t.update.updateNowBtn}
          </button>
        </div>
      </div>
    </div>
  );
};
