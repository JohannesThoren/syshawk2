"use client";

import { useEffect, useState } from "react";
import {
  Area, AreaChart, CartesianGrid, ResponsiveContainer, Tooltip, XAxis, YAxis,
} from "recharts";
import { fetchTrend, formatBytes, TrendPoint, TrendRange } from "@/lib/api";

const percent = (v: number) => `${v.toFixed(0)}%`;
const rate = (v: number) => `${formatBytes(v)}/s`;

// How many periods each drawn point covers. Merging keeps the highest value,
// so smoothing never becomes an average.
const SMOOTHING = [
  { key: "off", merge: 1 },
  { key: "some", merge: 2 },
  { key: "more", merge: 4 },
] as const;
type Smoothing = (typeof SMOOTHING)[number]["key"];
const STORAGE_KEY = "trend-smoothing";

function merged(points: TrendPoint[], size: number): TrendPoint[] {
  if (size === 1) return points;
  const result: TrendPoint[] = [];
  for (let i = 0; i < points.length; i += size) {
    const group = points.slice(i, i + size);
    const peak = (key: Series["key"]) => {
      const known = group.map((p) => p[key]).filter((v): v is number => v !== null);
      return known.length ? Math.max(...known) : null;
    };
    result.push({
      time: group[0].time,
      cpu: peak("cpu"), mem: peak("mem"), disk: peak("disk"), rx: peak("rx"), tx: peak("tx"),
    });
  }
  return result;
}

interface Series {
  key: keyof TrendPoint;
  name: string;
  color: string;
}

function Chart({ title, points, series, format, max, label, curve }: {
  title: string;
  points: TrendPoint[];
  series: Series[];
  format: (v: number) => string;
  max?: number;
  label: (time: string) => string;
  curve: "linear" | "monotone";
}) {
  return (
    <div className="card">
      <h3 className="label">{title}</h3>
      <ResponsiveContainer width="100%" height={180}>
        <AreaChart data={points} margin={{ top: 4, right: 4, bottom: 0, left: 0 }}>
          <CartesianGrid stroke="var(--lg-line)" strokeDasharray="3 3" vertical={false} />
          <XAxis dataKey="time" tickFormatter={label} minTickGap={50} tickLine={false}
            tick={{ fill: "var(--lg-muted)", fontSize: 11 }} axisLine={{ stroke: "var(--lg-line)" }} />
          <YAxis domain={[0, max ?? "auto"]} width={64} tickFormatter={format} tickLine={false}
            axisLine={false} tick={{ fill: "var(--lg-muted)", fontSize: 11 }} />
          <Tooltip labelFormatter={(t) => label(String(t))} formatter={(v) => format(Number(v))}
            contentStyle={{ background: "var(--lg-surface)", border: "1px solid var(--lg-line)", fontSize: 12 }} />
          {series.map((s) => (
            <Area key={s.key} type={curve} dataKey={s.key} name={s.name} stroke={s.color} strokeWidth={1.5}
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
  const [smoothing, setSmoothing] = useState<Smoothing>("off");

  // Read after mounting: storage does not exist while the page is prerendered.
  useEffect(() => {
    try {
      const saved = SMOOTHING.find((s) => s.key === localStorage.getItem(STORAGE_KEY));
      if (saved) setSmoothing(saved.key);
    } catch {}
  }, []);

  const choose = (key: Smoothing) => {
    setSmoothing(key);
    try {
      localStorage.setItem(STORAGE_KEY, key);
    } catch {}
  };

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
  const { merge } = SMOOTHING.find((s) => s.key === smoothing)!;
  const curve: "linear" | "monotone" = merge === 1 ? "linear" : "monotone";
  const shared = { points: merged(points, merge), label, curve };

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-2 font-mono text-xs text-muted">
        <p className="mr-auto">The highest value in each period. Gaps: no data.</p>
        <div className="flex items-center gap-1" role="group" aria-label="smoothing">
          <span>smoothing</span>
          {SMOOTHING.map((s) => (
            <button key={s.key} onClick={() => choose(s.key)} aria-pressed={smoothing === s.key}
              className={smoothing === s.key ? "btn btn-primary" : "btn"}>
              {s.key}
            </button>
          ))}
        </div>
      </div>
      <Chart {...shared} title="cpu" max={100} format={percent} series={[
        { key: "cpu", name: "peak", color: "var(--lg-accent)" },
      ]} />
      <Chart {...shared} title="memory" max={100} format={percent} series={[
        { key: "mem", name: "peak", color: "var(--lg-accent)" },
      ]} />
      <Chart {...shared} title="disk" max={100} format={percent} series={[
        { key: "disk", name: "peak", color: "var(--lg-accent)" },
      ]} />
      <Chart {...shared} title="download" format={rate} series={[
        { key: "rx", name: "peak", color: "var(--lg-info)" },
      ]} />
      <Chart {...shared} title="upload" format={rate} series={[
        { key: "tx", name: "peak", color: "var(--lg-accent)" },
      ]} />
    </div>
  );
}
