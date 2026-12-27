import { SEVERITY_BADGE, severity } from "@/lib/severity";
import { GraphSize, SIZES } from "@/lib/useGraphSizes";
import { MetricChart, Series } from "./MetricChart";

export function MetricCard({
  label,
  value,
  sub,
  series,
  max,
  pct,
  size,
  onResize,
  onClick,
}: {
  label: string;
  value: React.ReactNode;
  sub?: string;
  series: Series[];
  max?: number;
  /** Set for percentage metrics to show a status badge. */
  pct?: number;
  size: GraphSize;
  /** Set while the layout is being edited. */
  onResize?: (size: GraphSize) => void;
  onClick: () => void;
}) {
  const badge = pct === undefined ? null : SEVERITY_BADGE[severity(pct)];
  return (
    <div className={`flex min-w-0 flex-col gap-2 ${SIZES[size].span}`}>
      {onResize && (
        <div className="flex gap-2" role="group" aria-label={`size of ${label}`}>
          {(Object.keys(SIZES) as GraphSize[]).map((s) => (
            <button key={s} onClick={() => onResize(s)} aria-pressed={s === size}
              className={s === size ? "btn btn-primary" : "btn"}>
              {s.toUpperCase()}
            </button>
          ))}
        </div>
      )}
      <button onClick={onClick}
        className="card w-full flex-1 cursor-pointer text-left hover:!border-control">
        <div className="flex items-baseline justify-between gap-2">
          <span className="label">{label}</span>
          {sub && <span className="truncate font-mono text-xs text-muted">{sub}</span>}
        </div>
        <div className="flex items-center justify-between gap-2">
          <span className="tabular font-mono text-2xl font-bold">{value}</span>
          {badge && <span className={badge.className}>{badge.text}</span>}
        </div>
        <div className="-mx-1 mt-2">
          <MetricChart series={series} max={max} height={SIZES[size].height} />
        </div>
      </button>
    </div>
  );
}
