import { SEVERITY_BADGE, severity } from "@/lib/severity";
import { MetricChart } from "./MetricChart";

export function MetricCard({
  label,
  value,
  sub,
  history,
  color,
  max,
  pct,
  onClick,
}: {
  label: string;
  value: string;
  sub?: string;
  history: number[];
  color: string;
  max?: number;
  /** Set for percentage metrics to show a status badge. */
  pct?: number;
  onClick?: () => void;
}) {
  const badge = pct === undefined ? null : SEVERITY_BADGE[severity(pct)];
  return (
    <button onClick={onClick} disabled={!onClick}
      className="card w-full min-w-0 text-left enabled:cursor-pointer enabled:hover:!border-control">
      <div className="flex items-baseline justify-between gap-2">
        <span className="label">{label}</span>
        {sub && <span className="truncate font-mono text-xs text-muted">{sub}</span>}
      </div>
      <div className="flex items-center justify-between gap-2">
        <span className="tabular font-mono text-2xl font-bold">{value}</span>
        {badge && <span className={badge.className}>{badge.text}</span>}
      </div>
      <div className="-mx-1 mt-2">
        <MetricChart data={history} color={color} max={max} />
      </div>
    </button>
  );
}
