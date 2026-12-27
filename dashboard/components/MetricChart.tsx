"use client";

import { AreaChart, Area, ResponsiveContainer, YAxis } from "recharts";

export interface Series {
  data: number[];
  color: string;
}

export function MetricChart({
  series,
  max,
  height,
}: {
  series: Series[];
  max?: number;
  height: number;
}) {
  const points = (series[0]?.data ?? []).map((_, i) =>
    Object.fromEntries(series.map((s, n) => [`v${n}`, s.data[i] ?? 0]))
  );
  return (
    <ResponsiveContainer width="100%" height={height}>
      <AreaChart data={points} margin={{ top: 4, right: 0, bottom: 0, left: 0 }}>
        <YAxis hide domain={[0, max ?? "dataMax"]} />
        {series.map((s, n) => (
          <Area
            key={n}
            type="monotone"
            dataKey={`v${n}`}
            stroke={s.color}
            strokeWidth={1.5}
            fill={s.color}
            fillOpacity={0.15}
            isAnimationActive={false}
          />
        ))}
      </AreaChart>
    </ResponsiveContainer>
  );
}
