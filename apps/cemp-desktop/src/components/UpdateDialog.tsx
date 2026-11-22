import React, { useEffect, useState } from "react";
import type { UpdateCheckResult, UpdateProgressEvent } from "../types/cemp";

interface UpdateDialogProps {
  update: UpdateCheckResult | null;
  onLater: () => void;
  onInstall: () => Promise<void>;
  onSubscribeProgress: (
    cb: (progress: UpdateProgressEvent) => void
  ) => Promise<() => void>;
}

export const UpdateDialog: React.FC<UpdateDialogProps> = ({
  update,
  onLater,
  onInstall,
  onSubscribeProgress,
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
      className="fixed inset-0 z-50 flex items-end justify-center"
      style={{ backgroundColor: "rgba(0, 0, 0, 0.55)" }}
      role="dialog"
      aria-modal="true"
      aria-label="Update available"
    >
      <div
        className="w-full max-w-[520px] border-t p-4 space-y-3"
        style={{
          backgroundColor: "var(--paper)",
          borderColor: "var(--rule)",
          borderRadius: "2px 2px 0 0",
        }}
      >
        <div className="space-y-1">
          <div className="micro-label" style={{ color: "var(--accent)" }}>
            Release Available
          </div>
          <h2 className="text-sm font-semibold">Update available</h2>
          <div
            className="font-mono-num text-xs"
            style={{ color: "var(--ink-muted)" }}
          >
            v{update.current_version} → v{update.latest_version ?? "latest"}
          </div>
        </div>

        {update.notes && (
          <div
            className="max-h-28 overflow-y-auto border p-2.5 text-xs whitespace-pre-wrap leading-relaxed"
            style={{
              backgroundColor: "var(--paper-2)",
              borderColor: "var(--rule)",
              borderRadius: "2px",
              color: "var(--ink)",
            }}
          >
            {update.notes}
          </div>
        )}

        <p className="text-[11px]" style={{ color: "var(--ink-muted)" }}>
          The server will stop during the update.
        </p>

        {installing && (
          <div
            className="font-mono-num text-xs"
            style={{ color: "var(--accent)" }}
          >
            {pct !== null
              ? `Downloading… ${pct}%`
              : "Downloading update package…"}
          </div>
        )}

        {error && (
          <div
            className="border p-2 text-xs"
            style={{
              borderColor: "var(--danger)",
              borderRadius: "2px",
              color: "var(--danger)",
            }}
          >
            {error}
          </div>
        )}

        <div
          className="flex items-center justify-end gap-2 pt-2 border-t"
          style={{ borderColor: "var(--rule)" }}
        >
          <button
            type="button"
            disabled={installing}
            onClick={onLater}
            className="border px-3 py-1.5 text-xs font-medium disabled:opacity-50"
            style={{
              borderColor: "var(--rule)",
              borderRadius: "2px",
              color: "var(--ink)",
            }}
          >
            Later
          </button>
          <button
            type="button"
            disabled={installing}
            onClick={() => void handleUpdateNow()}
            className="border px-3.5 py-1.5 text-xs font-semibold disabled:opacity-50"
            style={{
              backgroundColor: "var(--accent)",
              borderColor: "var(--accent)",
              borderRadius: "2px",
              color: "var(--paper)",
            }}
          >
            {installing ? "Updating…" : "Update now"}
          </button>
        </div>
      </div>
    </div>
  );
};
