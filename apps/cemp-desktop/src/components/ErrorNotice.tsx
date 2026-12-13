import { useId, useState } from "react";
import { ChevronDown, X } from "lucide-react";
import type { TranslationDict } from "../i18n/translations";

export function ErrorNotice({
  message,
  labels,
  onDismiss,
}: {
  message: string;
  labels: TranslationDict["errors"];
  onDismiss: () => void;
}) {
  const [expanded, setExpanded] = useState(false);
  const detailsId = useId();

  return (
    <div
      role="alert"
      className="relative z-20 mb-3 rounded-lg bg-[var(--error-container)] px-3 py-2 text-xs"
      style={{ color: "#ffdad6" }}
    >
      <div className="flex items-center gap-2">
        <button
          type="button"
          className="flex min-w-0 flex-1 cursor-pointer items-center gap-2 text-left"
          aria-label={expanded ? labels.hideDetails : labels.showDetails}
          aria-expanded={expanded}
          aria-controls={detailsId}
          onClick={() => setExpanded(!expanded)}
        >
          <ChevronDown size={14} aria-hidden="true" className={expanded ? "shrink-0 rotate-180" : "shrink-0"} />
          <span className="truncate">{expanded ? labels.hideDetails : message}</span>
        </button>
        <button
          type="button"
          className="shrink-0 cursor-pointer"
          aria-label={labels.dismiss}
          onClick={onDismiss}
        >
          <X size={14} aria-hidden="true" />
        </button>
      </div>
      <p
        id={detailsId}
        hidden={!expanded}
        className="absolute inset-x-0 top-full mt-1 max-h-[45vh] select-text overflow-y-auto rounded-lg bg-[var(--error-container)] px-3 py-2 whitespace-pre-wrap shadow-lg [overflow-wrap:anywhere]"
      >
        {message}
      </p>
    </div>
  );
}
