"use client";

import { useEffect, useState } from "react";
import {
  Area, AreaChart, CartesianGrid, ResponsiveContainer, Tooltip, XAxis, YAxis,
} from "recharts";
import { fetchTrend, formatBytes, TrendPoint, TrendRange } from "@/lib/api";

const percent = (v: number) => `${v.toFixed(0)}%`;
const rate = (v: number) => `${formatBytes(v)}/s`;
// Periods drawn as one, so that single teeth can be told apart.
const MERGE = 3;

/** The most extreme value of several periods; never an average. */
function extreme(values: (number | null)[], pick: (...v: number[]) => number) {
  const known = values.filter((v): v is number => v !== null);
  return known.length ? pick(...known) : null;
}

interface Series {
  key: "cpu" | "mem" | "disk" | "rx" | "tx";
  name: string;
  color: string;
}

function Chart({ title, points, series, format, max, label }: {
  title: string;
  points: TrendPoint[];
  series: Series[];
  format: (v: number) => string;
  max?: number;
  label: (time: string) => string;
}) {
  // Lowest then highest within every step, so the line shows the whole swing.
  const data = [];
  for (let i = 0; i < points.length; i += MERGE) {
    const group = points.slice(i, i + MERGE);
    const start = Date.parse(group[0].time);
    const step = points.length > 1 ? Date.parse(points[1].time) - Date.parse(points[0].time) : 0;
    const middle = new Date(start + (step * group.length) / 2).toISOString();
    const low: Record<string, string | number | null> = { time: group[0].time };
    const high: Record<string, string | number | null> = { time: middle };
    for (const s of series) {
      low[s.key] = extreme(group.map((p) => p.low[s.key]), Math.min);
      high[s.key] = extreme(group.map((p) => p[s.key]), Math.max);
    }
    data.push(low, high);
  }
  return (
    <div className="card">
      <h3 className="label">{title}</h3>
      <ResponsiveContainer width="100%" height={180}>
        <AreaChart data={data} margin={{ top: 4, right: 4, bottom: 0, left: 0 }}>
          <CartesianGrid stroke="var(--lg-line)" strokeDasharray="3 3" vertical={false} />
          <XAxis dataKey="time" tickFormatter={label} minTickGap={50} tickLine={false}
            tick={{ fill: "var(--lg-muted)", fontSize: 11 }} axisLine={{ stroke: "var(--lg-line)" }} />
          <YAxis domain={[0, max ?? "auto"]} width={64} tickFormatter={format} tickLine={false}
            axisLine={false} tick={{ fill: "var(--lg-muted)", fontSize: 11 }} />
          <Tooltip labelFormatter={(t) => label(String(t))} formatter={(v) => format(Number(v))}
            contentStyle={{ background: "var(--lg-surface)", border: "1px solid var(--lg-line)", fontSize: 12 }} />
          {series.map((s) => (
            <Area key={s.key} type="monotone" dataKey={s.key} name={s.name} stroke={s.color} strokeWidth={1}
              fill={s.color} fillOpacity={0.15} dot={false} isAnimationActive={false} />
          ))}
        </AreaChart>
      </ResponsiveContainer>
    </div>
  );
}

export function TrendView({ probeId, range }: { probeId: string; range: TrendRange }) {
  const [points, setPoints] = useState<TrendPoint[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    setPoints(null);
    setError(null);
    const load = () =>
      fetchTrend(probeId, range)
        .then((p) => {
          if (cancelled) return;
          setPoints(p);
          setError(null);
        })
        .catch((e) => !cancelled && setError(e.message));
    load();
    const timer = setInterval(load, 60_000);
    return () => {
      cancelled = true;
      clearInterval(timer);
    };
  }, [probeId, range]);

  if (error) return <p role="alert" className="font-mono text-sm text-danger">✕ {error}</p>;
  if (!points) return <p className="font-mono text-sm text-muted">Loading…</p>;
  if (points.every((p) => p.cpu === null))
    return <p className="font-mono text-sm text-muted">No history for this period yet.</p>;

  const label = (time: string) =>
    new Date(time).toLocaleString([], range === "24h"
      ? { hour: "2-digit", minute: "2-digit" }
      : { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
  const shared = { points, label };

  return (
    <div className="space-y-4">
      <p className="font-mono text-xs text-muted">Lowest and highest value in each period. Gaps: no data.</p>
      <Chart {...shared} title="cpu" max={100} format={percent} series={[
        { key: "cpu", name: "value", color: "var(--lg-accent)" },
      ]} />
      <Chart {...shared} title="memory" max={100} format={percent} series={[
        { key: "mem", name: "value", color: "var(--lg-accent)" },
      ]} />
      <Chart {...shared} title="disk" max={100} format={percent} series={[
        { key: "disk", name: "value", color: "var(--lg-accent)" },
      ]} />
      <Chart {...shared} title="download" format={rate} series={[
        { key: "rx", name: "value", color: "var(--lg-info)" },
      ]} />
      <Chart {...shared} title="upload" format={rate} series={[
        { key: "tx", name: "value", color: "var(--lg-accent)" },
      ]} />
    </div>
  );
}
