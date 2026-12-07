import React, { useRef } from "react";
import { Check } from "lucide-react";
import autocadLogo from "../../../../docs/logo/apps/autocad.png";
import blenderLogo from "../../../../docs/logo/apps/blender.png";
import dxfLogo from "../../../../docs/logo/apps/dxf.png";
import excelLogo from "../../../../docs/logo/apps/excel.png";
import primaveraLogo from "../../../../docs/logo/apps/primavera.png";
import pythonLogo from "../../../../docs/logo/apps/python.png";
import rfemLogo from "../../../../docs/logo/apps/rfem.png";
import sap2000Logo from "../../../../docs/logo/apps/sap2000.png";
import type { TranslationDict } from "../i18n/translations";
import type { IntegrationInventoryItem } from "../types/cemp";

interface IntegrationStripProps {
  integrations: IntegrationInventoryItem[] | null | "unavailable";
  t: TranslationDict;
}

const APPLICATIONS = [
  { id: "autocad", label: "AutoCAD", logo: autocadLogo, host: true },
  { id: "sap2000", label: "SAP2000", logo: sap2000Logo, host: true },
  { id: "rfem", label: "RFEM 6", logo: rfemLogo, host: true },
  { id: "excel", label: "Excel", logo: excelLogo, host: true },
  { id: "primavera", label: "Primavera", logo: primaveraLogo, host: true },
  { id: "blender", label: "Blender", logo: blenderLogo, host: false },
  { id: "headless_dxf", label: "DXF", logo: dxfLogo, host: false },
  { id: "python_runtime", label: "Python", logo: pythonLogo, host: false },
] as const;

function integrationDetails(item: IntegrationInventoryItem, host: boolean, t: TranslationDict) {
  const installed = item.installed_on_machine;
  const connected = item.connected_and_operational;
  const installStatus = item.installation_status ?? (installed ? "INSTALLED" : "NOT_INSTALLED");
  const connectStatus = item.connectivity_status ?? (connected ? "CONNECTED" : "NOT_CONNECTED");
  const capability = item.capability_status ?? (connected ? "FULL" : installed ? "PARTIAL" : "UNAVAILABLE");
  const summary = host
    ? installed ? t.home.installationDetected : t.home.installationNotDetected
    : item.status_code;
  return `${item.name}: ${summary} [Install=${installStatus}, Connect=${connectStatus}, Capability=${capability}]. ${item.explanation}`;
}

export const IntegrationStrip: React.FC<IntegrationStripProps> = ({ integrations, t }) => {
  const stripDrag = useRef<{ pointerId: number; startX: number; startScroll: number } | null>(null);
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
    <div
      className="integration-strip"
      role="group"
      aria-label={t.home.integrationsLabel}
      tabIndex={apps.length ? 0 : undefined}
      onPointerDown={event => {
        const strip = event.currentTarget;
        if (event.pointerType !== "mouse" || event.button !== 0 || strip.scrollWidth <= strip.clientWidth) return;
        if (!window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
        stripDrag.current = { pointerId: event.pointerId, startX: event.clientX, startScroll: strip.scrollLeft };
        strip.setPointerCapture(event.pointerId);
      }}
      onPointerMove={event => {
        const drag = stripDrag.current;
        if (drag?.pointerId === event.pointerId) {
          event.currentTarget.scrollLeft = drag.startScroll + drag.startX - event.clientX;
        }
      }}
      onLostPointerCapture={() => { stripDrag.current = null; }}
    >
      {scanMessage && (
        <div
          role="status"
          className={integrations === null ? "sr-only" : "pb-2 text-center text-[11px] text-[var(--outline)]"}
        >
          {scanMessage}
        </div>
      )}
      {!!apps.length && (
        <div className="integration-track">
          {[false, true].map(copy => (
            <ul
              key={copy ? "copy" : "primary"}
              className={copy ? "integration-list integration-copy" : "integration-list"}
              aria-hidden={copy || undefined}
              aria-busy={copy ? undefined : integrations === null}
            >
              {apps.map(({ id, label, logo, host }) => {
                const item = byId.get(id);
                const details = item ? integrationDetails(item, host, t) : null;
                const detected = item?.installed_on_machine || (id === "blender" && item?.worker_available);
                return (
                  <li key={id} className="integration-card" title={details ?? scanMessage ?? undefined}>
                    <img src={logo} alt="" draggable={false} className="h-3.5 w-3.5 shrink-0 object-contain" />
                    <span>{label}</span>
                    {detected && <Check className="ml-auto h-3 w-3 shrink-0 text-[var(--tertiary)]" aria-hidden="true" />}
                    {details && !copy && <span className="sr-only"> {details}</span>}
                  </li>
                );
              })}
            </ul>
          ))}
        </div>
      )}
    </div>
  );
};
