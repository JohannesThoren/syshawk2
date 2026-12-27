"use client";

import { useId } from "react";
import {
  Area, AreaChart, Bar, BarChart, Line, LineChart,
  ReferenceLine, ResponsiveContainer, YAxis,
} from "recharts";
import { GraphType } from "@/lib/useGraphSettings";

export interface Series {
  data: number[];
  color: string;
}

export function MetricChart({
  series,
  max,
  height,
  type,
  mirror,
  sync,
}: {
  series: Series[];
  max?: number;
  height: number;
  type: GraphType;
  /** Network graph, as in btop: dotted columns, the second series downwards
   *  from a middle line. Overrides type. */
  mirror?: boolean;
  /** With mirror: use the same scale above and below. */
  sync?: boolean;
}) {
  const id = useId().replace(/:/g, "");
  const mirrored = !!mirror && series.length === 2;

  // A mirrored graph is normalised to -1..1 so each half can have its own scale.
  const peaks = series.map((s) => Math.max(0, ...s.data));
  const scale = (n: number) => (sync ? Math.max(...peaks) : peaks[n]) || 1;

  const points = (series[0]?.data ?? []).map((_, i) =>
    Object.fromEntries(
      series.map((s, n) => {
        const v = s.data[i] ?? 0;
        return [`v${n}`, mirrored ? ((n === 1 ? -1 : 1) * v) / scale(n) : v];
      })
    )
  );
  const domain: [number, number | "dataMax"] = mirrored ? [-1, 1] : [0, max ?? "dataMax"];
  const axis = <YAxis hide domain={domain} />;
  const margin = { top: 4, right: 0, bottom: 0, left: 0 };

  return (
    <ResponsiveContainer width="100%" height={height}>
      {!mirrored && type === "area" ? (
        <AreaChart data={points} margin={margin}>
          {axis}
          {series.map((s, n) => (
            <Area key={n} type="monotone" dataKey={`v${n}`} stroke={s.color} strokeWidth={1.5}
              fill={s.color} fillOpacity={0.15} isAnimationActive={false} />
          ))}
        </AreaChart>
      ) : !mirrored && type === "line" ? (
        <LineChart data={points} margin={margin}>
          {axis}
          {series.map((s, n) => (
            <Line key={n} type="linear" dataKey={`v${n}`} stroke={s.color} strokeWidth={1.5}
              dot={false} isAnimationActive={false} />
          ))}
        </LineChart>
      ) : (
        <BarChart data={points} margin={margin} stackOffset={mirrored ? "sign" : "none"}
          barCategoryGap={mirrored ? 0 : 1} barGap={0}>
          <defs>
            {series.map((s, n) => (
              <pattern key={n} id={`${id}-${n}`} width="4" height="4" patternUnits="userSpaceOnUse">
                <circle cx="2" cy="2" r="1.4" style={{ fill: s.color }} />
              </pattern>
            ))}
          </defs>
          {axis}
          {mirrored && <ReferenceLine y={0} stroke="var(--lg-line)" />}
          {series.map((s, n) => (
            <Bar key={n} dataKey={`v${n}`} stackId={mirrored ? "net" : undefined}
              fill={mirrored ? `url(#${id}-${n})` : s.color} isAnimationActive={false} />
          ))}
        </BarChart>
      )}
    </ResponsiveContainer>
  );
}
