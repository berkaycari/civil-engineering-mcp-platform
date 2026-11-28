import React, { useMemo } from "react";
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

function randomRevealDelays(count: number): number[] {
  const delays = Array.from({ length: count }, (_, index) => index * 75);
  for (let index = count - 1; index > 0; index--) {
    const swap = Math.floor(Math.random() * (index + 1));
    [delays[index], delays[swap]] = [delays[swap], delays[index]];
  }
  if (count > 1 && delays.every((delay, index) => delay === index * 75)) {
    [delays[0], delays[1]] = [delays[1], delays[0]];
  }
  return delays;
}

export const IntegrationStrip: React.FC<IntegrationStripProps> = ({
  integrations,
  t,
}) => {
  const delays = useMemo(
    () => randomRevealDelays(Array.isArray(integrations) ? integrations.length : 0),
    [integrations]
  );

  if (integrations === "unavailable" || integrations?.length === 0) {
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

  const chips = integrations === null
    ? Object.entries(SHORT_LABELS).map(([id, label]) => ({ id, label, status: null }))
    : integrations.map(item => {
        const host = DESKTOP_HOSTS.has(item.id);
        const installStatus =
          item.installation_status ??
          (item.installed_on_machine ? "INSTALLED" : "NOT_INSTALLED");
        const connectStatus =
          item.connectivity_status ??
          (item.connected_and_operational ? "CONNECTED" : "NOT_CONNECTED");
        const capabilityStatus =
          item.capability_status ??
          (item.connected_and_operational ? "FULL" : item.installed_on_machine ? "PARTIAL" : "UNAVAILABLE");
        const installed = item.installed_on_machine;
        const connected = item.connected_and_operational;
        const fullyReady = installed && connected && capabilityStatus === "FULL";
        const available = host ? installed : connected;
        const partial = host
          ? installed && (!connected || capabilityStatus !== "FULL")
          : connected && capabilityStatus !== "FULL";
        const statusSummary = host
          ? !installed
            ? t.home.installationNotDetected
            : connected && !partial
              ? t.home.installationDetected
              : `${t.home.installationDetected} (${connectStatus})`
          : item.status_code;
        return {
          id: item.id,
          label: SHORT_LABELS[item.id] ?? item.name,
          status: {
            available,
            fullyReady,
            partial,
            details: `${item.name}: ${statusSummary} [Install=${installStatus}, Connect=${connectStatus}, Capability=${capabilityStatus}]. ${item.explanation}`,
          },
        };
      });

  return (
    <div className="integration-ticker py-1" role="group" aria-label="Integrations" tabIndex={0}>
      {integrations === null && (
        <span role="status" className="sr-only">{t.home.scanningIntegrations}</span>
      )}
      <div className="integration-ticker-track">
        {[false, true].map(copy => (
          <div
            key={copy ? "copy" : "primary"}
            role="list"
            aria-hidden={copy || integrations === null}
            className={`integration-ticker-set${copy ? " integration-ticker-copy" : ""}`}
          >
            {chips.map(({ id, label, status }, index) => {
              const StatusIcon = status?.available ? Check : X;
              const animationDelay = `${delays[index] ?? 0}ms`;
              return (
                <div
                  key={id}
                  role="listitem"
                  className="flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-md px-2.5 py-1 font-mono-num text-[11px] font-medium"
                  style={{
                    backgroundColor: "var(--surface-low)",
                    color: status ? status.available ? "var(--on-surface)" : "var(--outline)" : "var(--on-surface-variant)",
                  }}
                  title={status?.details}
                >
                  <span aria-hidden="true" className="relative h-3 w-3 shrink-0">
                    <span
                      className={`integration-scan-mark${status ? " integration-scan-exit" : ""}`}
                      style={{ animationDelay }}
                    >
                      <span style={{ animationDelay: `${index * 110}ms` }} />
                    </span>
                    {status && (
                      <StatusIcon
                        className="integration-result-mark absolute inset-0 h-3 w-3"
                        strokeWidth={2.5}
                        style={{
                          animationDelay,
                          color: status.fullyReady
                            ? "var(--tertiary)"
                            : status.partial
                              ? "var(--primary)"
                              : "var(--error)",
                        }}
                      />
                    )}
                  </span>
                  {label}
                </div>
              );
            })}
          </div>
        ))}
      </div>
    </div>
  );
};
