import React from "react";
import {
  Blocks, Box, CalendarDays, Check, CircleAlert, CodeXml, DraftingCompass,
  FileCode2, Table2, Waypoints, X,
} from "lucide-react";
import type { TranslationDict } from "../i18n/translations";
import type { IntegrationInventoryItem } from "../types/cemp";

interface IntegrationStripProps {
  integrations: IntegrationInventoryItem[] | null | "unavailable";
  t: TranslationDict;
}

const APPLICATIONS = [
  { id: "autocad", label: "AutoCAD", Icon: DraftingCompass, host: true },
  { id: "sap2000", label: "SAP2000", Icon: Waypoints, host: true },
  { id: "rfem", label: "RFEM 6", Icon: Blocks, host: true },
  { id: "excel", label: "Excel", Icon: Table2, host: true },
  { id: "primavera", label: "Primavera", Icon: CalendarDays, host: true },
  { id: "blender", label: "Blender", Icon: Box, host: false },
  { id: "headless_dxf", label: "DXF", Icon: FileCode2, host: false },
  { id: "python_runtime", label: "Python", Icon: CodeXml, host: false },
] as const;

function integrationStatus(item: IntegrationInventoryItem, host: boolean, t: TranslationDict) {
  const installed = item.installed_on_machine;
  const connected = item.connected_and_operational;
  const installStatus = item.installation_status ?? (installed ? "INSTALLED" : "NOT_INSTALLED");
  const connectStatus = item.connectivity_status ?? (connected ? "CONNECTED" : "NOT_CONNECTED");
  const capability = item.capability_status ?? (connected ? "FULL" : installed ? "PARTIAL" : "UNAVAILABLE");
  const available = item.id === "blender" ? item.worker_available : host ? installed : connected;
  const ready = available && connected && capability === "FULL";
  const summary = host
    ? installed ? t.home.installationDetected : t.home.installationNotDetected
    : item.status_code;
  return {
    Icon: ready ? Check : available ? CircleAlert : X,
    color: ready ? "var(--tertiary)" : available ? "var(--primary)" : "var(--error)",
    details: `${item.name}: ${summary} [Install=${installStatus}, Connect=${connectStatus}, Capability=${capability}]. ${item.explanation}`,
  };
}

export const IntegrationStrip: React.FC<IntegrationStripProps> = ({ integrations, t }) => {
  const byId = new Map(Array.isArray(integrations) ? integrations.map(item => [item.id, item]) : []);
  const apps = Array.isArray(integrations)
    ? APPLICATIONS.filter(app => byId.has(app.id))
    : APPLICATIONS;
  const scanMessage = integrations === null
    ? t.home.scanningIntegrations
    : integrations === "unavailable"
      ? t.home.integrationsUnavailable
      : !apps.length ? t.home.noIntegrationResults : null;

  return (
    <div role="group" aria-label={t.home.integrationsLabel}>
      {scanMessage && (
        <div
          role="status"
          className={integrations === null ? "sr-only" : "pb-2 text-center text-[11px] text-[var(--outline)]"}
        >
          {scanMessage}
        </div>
      )}
      {!!apps.length && (
        <ul className="integration-grid" aria-busy={integrations === null}>
          {apps.map(({ id, label, Icon, host }) => {
            const item = byId.get(id);
            const status = item ? integrationStatus(item, host, t) : null;
            return (
              <li
                key={id}
                className="integration-card"
                title={status?.details}
              >
                <Icon className="h-3.5 w-3.5 shrink-0 text-[var(--on-surface-variant)]" aria-hidden="true" />
                <span className="grow">{label}</span>
                {status ? (
                  <>
                    <status.Icon className="h-3 w-3 shrink-0" style={{ color: status.color }} aria-hidden="true" />
                    <span className="sr-only"> {status.details}</span>
                  </>
                ) : integrations === null ? (
                  <span aria-hidden="true" className="integration-scan-dot" />
                ) : null}
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
};
