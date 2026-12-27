"use client";

import { useEffect, useState } from "react";
import {
  Area, CartesianGrid, ComposedChart, Line, ResponsiveContainer, Tooltip, XAxis, YAxis,
} from "recharts";
import { fetchTrend, formatBytes, TrendPoint, TrendRange } from "@/lib/api";

const percent = (v: number) => `${v.toFixed(0)}%`;
const rate = (v: number) => `${formatBytes(v)}/s`;

interface Series {
  key: keyof TrendPoint;
  name: string;
  color: string;
  /** Peaks are drawn as a thin line over the filled average. */
  peak?: boolean;
}

function Chart({ title, points, series, format, max, label }: {
  title: string;
  points: TrendPoint[];
  series: Series[];
  format: (v: number) => string;
  max?: number;
  label: (time: string) => string;
}) {
  return (
    <div className="card">
      <h3 className="label">{title}</h3>
      <ResponsiveContainer width="100%" height={180}>
        <ComposedChart data={points} margin={{ top: 4, right: 4, bottom: 0, left: 0 }}>
          <CartesianGrid stroke="var(--lg-line)" strokeDasharray="3 3" vertical={false} />
          <XAxis dataKey="time" tickFormatter={label} minTickGap={50} tickLine={false}
            tick={{ fill: "var(--lg-muted)", fontSize: 11 }} axisLine={{ stroke: "var(--lg-line)" }} />
          <YAxis domain={[0, max ?? "auto"]} width={64} tickFormatter={format} tickLine={false}
            axisLine={false} tick={{ fill: "var(--lg-muted)", fontSize: 11 }} />
          <Tooltip labelFormatter={(t) => label(String(t))} formatter={(v) => format(Number(v))}
            contentStyle={{ background: "var(--lg-surface)", border: "1px solid var(--lg-line)", fontSize: 12 }} />
          {series.map((s) =>
            s.peak ? (
              <Line key={s.key} dataKey={s.key} name={s.name} stroke={s.color} strokeWidth={1}
                strokeOpacity={0.6} dot={false} isAnimationActive={false} />
            ) : (
              <Area key={s.key} dataKey={s.key} name={s.name} stroke={s.color} strokeWidth={1.5}
                fill={s.color} fillOpacity={0.15} dot={false} isAnimationActive={false} />
            )
          )}
        </ComposedChart>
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
      <p className="font-mono text-xs text-muted">Filled: average. Thin line: peak. Gaps: no data.</p>
      <Chart {...shared} title="cpu" max={100} format={percent} series={[
        { key: "cpu", name: "average", color: "var(--lg-accent)" },
        { key: "cpu_max", name: "peak", color: "var(--lg-accent)", peak: true },
      ]} />
      <Chart {...shared} title="memory" max={100} format={percent} series={[
        { key: "mem", name: "average", color: "var(--lg-accent)" },
        { key: "mem_max", name: "peak", color: "var(--lg-accent)", peak: true },
      ]} />
      <Chart {...shared} title="disk" max={100} format={percent} series={[
        { key: "disk", name: "used", color: "var(--lg-accent)" },
      ]} />
      <Chart {...shared} title="download" format={rate} series={[
        { key: "rx", name: "average", color: "var(--lg-info)" },
        { key: "rx_max", name: "peak", color: "var(--lg-info)", peak: true },
      ]} />
      <Chart {...shared} title="upload" format={rate} series={[
        { key: "tx", name: "average", color: "var(--lg-accent)" },
        { key: "tx_max", name: "peak", color: "var(--lg-accent)", peak: true },
      ]} />
    </div>
  );
}
