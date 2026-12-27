export type Severity = "ok" | "warn" | "danger";

export function severity(pct: number): Severity {
  return pct >= 90 ? "danger" : pct >= 75 ? "warn" : "ok";
}

export const severityColor = (pct: number) => `var(--lg-${severity(pct)})`;

export const SEVERITY_BADGE: Record<Severity, { className: string; text: string }> = {
  ok: { className: "badge badge-ok", text: "✓ ok" },
  warn: { className: "badge badge-warn", text: "▲ high" },
  danger: { className: "badge badge-danger", text: "✕ critical" },
};
