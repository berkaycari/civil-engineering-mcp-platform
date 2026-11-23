import React from "react";
import { Check, X } from "lucide-react";
import type { TranslationDict } from "../i18n/translations";
import type { IntegrationInventoryItem } from "../types/cemp";

interface IntegrationStripProps {
  integrations: IntegrationInventoryItem[] | null | "unavailable";
  t: TranslationDict;
}

const SHORT_LABELS: Record<string, string> = {
  autocad: "AutoCAD",
  rfem: "RFEM 6",
  sap2000: "SAP2000",
  excel: "Excel",
  primavera: "Primavera",
  headless_dxf: "DXF",
  python_runtime: "Python",
  structural_dask: "DASK",
};

const DESKTOP_HOSTS = new Set(["autocad", "rfem", "sap2000", "excel", "primavera"]);
const GRID_CLASS = "grid grid-cols-3 gap-2 py-1";
const CHIP_CLASS = "flex min-w-0 items-center gap-1.5 rounded-md px-2.5 py-1 font-mono-num text-[11px] font-medium";

export const IntegrationStrip: React.FC<IntegrationStripProps> = ({
  integrations,
  t,
}) => {
  if (integrations === null) {
    return (
      <div role="status" className={GRID_CLASS}>
        <span className="sr-only">{t.home.scanningIntegrations}</span>
        {Object.entries(SHORT_LABELS).map(([id, label], index) => (
          <span
            key={id}
            aria-hidden="true"
            className={CHIP_CLASS}
            style={{ backgroundColor: "var(--surface-low)", color: "var(--on-surface-variant)" }}
          >
            <span className="integration-scan-mark">
              <span style={{ animationDelay: `${index * 110}ms` }} />
            </span>
            <span className="truncate">{label}</span>
          </span>
        ))}
      </div>
    );
  }
  if (integrations === "unavailable" || integrations.length === 0) {
    return (
      <div
        role="status"
        className="py-1.5 text-center font-mono-num text-[11px]"
        style={{ color: "var(--outline)" }}
      >
        {integrations === "unavailable" ? t.home.integrationsUnavailable : t.home.noIntegrationResults}
      </div>
    );
  }

  return (
    <div role="group" className={GRID_CLASS} aria-label="Integrations">
      {integrations.map((item, index) => {
        const label = SHORT_LABELS[item.id] ?? item.name;
        const host = DESKTOP_HOSTS.has(item.id);
        const available = host ? item.installed_on_machine : item.connected_and_operational;
        const status = host
          ? available ? t.home.installationDetected : t.home.installationNotDetected
          : item.status_code;
        const StatusIcon = available ? Check : X;
        const animationDelay = `${index * 75}ms`;
        return (
          <div
            key={item.id}
            className={CHIP_CLASS}
            style={{
              backgroundColor: "var(--surface-low)",
              color: available ? "var(--on-surface)" : "var(--outline)",
            }}
            title={`${item.name}: ${status}. ${item.explanation}`}
          >
            <span aria-hidden="true" className="relative h-3 w-3 shrink-0">
              <span className="integration-scan-mark integration-scan-exit" style={{ animationDelay }}>
                <span style={{ animationDelay: `${index * 110}ms` }} />
              </span>
              <StatusIcon
                className="integration-result-mark absolute inset-0 h-3 w-3"
                strokeWidth={2.5}
                style={{ animationDelay, color: available ? "var(--tertiary)" : "var(--error)" }}
              />
            </span>
            <span className="truncate">{label}</span>
          </div>
        );
      })}
    </div>
  );
};
