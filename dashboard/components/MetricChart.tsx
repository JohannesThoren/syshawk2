"use client";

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
  /** Draw the second series downwards from a middle line. */
  mirror?: boolean;
  /** With mirror: use the same scale above and below. */
  sync?: boolean;
}) {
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
  const axis = (
    <>
      <YAxis hide domain={domain} />
      {mirrored && <ReferenceLine y={0} stroke="var(--lg-line)" />}
    </>
  );
  const margin = { top: 4, right: 0, bottom: 0, left: 0 };

  return (
    <ResponsiveContainer width="100%" height={height}>
      {type === "area" ? (
        <AreaChart data={points} margin={margin}>
          {axis}
          {series.map((s, n) => (
            <Area key={n} type="monotone" dataKey={`v${n}`} stroke={s.color} strokeWidth={1.5}
              fill={s.color} fillOpacity={0.15} isAnimationActive={false} />
          ))}
        </AreaChart>
      ) : type === "line" ? (
        <LineChart data={points} margin={margin}>
          {axis}
          {series.map((s, n) => (
            <Line key={n} type="linear" dataKey={`v${n}`} stroke={s.color} strokeWidth={1.5}
              dot={false} isAnimationActive={false} />
          ))}
        </LineChart>
      ) : (
        <BarChart data={points} margin={margin} stackOffset={mirrored ? "sign" : "none"}
          barCategoryGap={1} barGap={0}>
          {axis}
          {series.map((s, n) => (
            <Bar key={n} dataKey={`v${n}`} stackId={mirrored ? "net" : undefined}
              fill={s.color} isAnimationActive={false} />
          ))}
        </BarChart>
      )}
    </ResponsiveContainer>
  );
}
