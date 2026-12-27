"use client";

import { useEffect, useRef, useState } from "react";
import { ProbeSummary, Snapshot } from "@/lib/types";
import { fetchHistory, formatBytes, formatUptime, timeAgo, TrendRange } from "@/lib/api";
import { TrendView } from "./TrendView";
import { StatusBadge } from "./StatusBadge";
import { ServerActions } from "./ServerActions";
import { ServiceList } from "./ServiceList";
import { DiskList } from "./DiskList";
import { severityColor } from "@/lib/severity";
import { useGraphSettings } from "@/lib/useGraphSettings";
import { MetricCard } from "./MetricCard";
import { ProcessTable } from "./ProcessTable";
import { MetricDetailModal, MetricKind } from "./MetricDetailModal";

const HISTORY_WINDOW = 120;

export function ServerDetail({ probe }: { probe: ProbeSummary }) {
  const [history, setHistory] = useState<Snapshot[]>([]);
  const [openMetric, setOpenMetric] = useState<MetricKind | null>(null);
  const [editingLayout, setEditingLayout] = useState(false);
  const [range, setRange] = useState<TrendRange | null>(null);
  const { graphs, syncNetwork, setGraph, setSyncNetwork } = useGraphSettings();
  const lastTimestamp = useRef<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    setHistory([]);
    setOpenMetric(null);
    lastTimestamp.current = null;
    fetchHistory(probe.id)
      .then((data) => {
        if (cancelled) return;
        setHistory(data.slice(-HISTORY_WINDOW));
        lastTimestamp.current = data.at(-1)?.timestamp ?? null;
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [probe.id]);

  useEffect(() => {
    const latest = probe.latest;
    if (!latest || latest.timestamp === lastTimestamp.current) return;
    lastTimestamp.current = latest.timestamp;
    setHistory((prev) => [...prev, latest].slice(-HISTORY_WINDOW));
  }, [probe.latest]);

  const latest = probe.latest;

  if (!latest) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-2 font-mono text-muted">
        <StatusBadge status={probe.status} />
        <p className="text-sm">
          {probe.status === "pending"
            ? "Waiting for this probe to check in for the first time."
            : "No data available yet."}
        </p>
        <ServerActions probe={probe} />
      </div>
    );
  }

  const memPct = (latest.memory.used_bytes / latest.memory.total_bytes) * 100;
  const rootDisk =
    latest.disks.find((d) => d.mount_point === "/") ?? latest.disks[0];
  const diskPct = rootDisk
    ? ((rootDisk.total_bytes - rootDisk.available_bytes) / rootDisk.total_bytes) * 100
    : 0;
  // Raw deltas are "bytes since the previous snapshot" - only a real
  // bytes/sec rate once divided by the actual elapsed time, since the
  // probe's report interval is configurable (and network jitter means
  // consecutive snapshots are never exactly evenly spaced).
  function bytesPerSec(
    curr: Snapshot,
    prev: Snapshot | undefined,
    key: "bytes_received_delta" | "bytes_transmitted_delta"
  ): number {
    if (!prev) return 0;
    const elapsedSec =
      (new Date(curr.timestamp).getTime() - new Date(prev.timestamp).getTime()) / 1000;
    if (elapsedSec <= 0) return 0;
    return curr.network.reduce((sum, n) => sum + n[key], 0) / elapsedSec;
  }

  const rxHistory = history.map((s, i) => bytesPerSec(s, history[i - 1], "bytes_received_delta"));
  const txHistory = history.map((s, i) => bytesPerSec(s, history[i - 1], "bytes_transmitted_delta"));
  const totalRx = latest.network.reduce((sum, n) => sum + n.bytes_received_total, 0);
  const totalTx = latest.network.reduce((sum, n) => sum + n.bytes_transmitted_total, 0);

  const cpuHistory = history.map((s) => s.cpu.global_usage_pct);
  const memHistory = history.map(
    (s) => (s.memory.used_bytes / s.memory.total_bytes) * 100
  );
  const diskHistory = history.map((s) => {
    const d = s.disks.find((x) => x.mount_point === "/") ?? s.disks[0];
    return d ? ((d.total_bytes - d.available_bytes) / d.total_bytes) * 100 : 0;
  });

  return (
    <div className="space-y-6 p-4 md:p-6">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div>
          <div className="flex items-center gap-3">
            <h1>{probe.name}</h1>
            <StatusBadge status={probe.status} />
          </div>
          <p className="mt-1 text-sm text-muted font-mono">
            {latest.hostname} · {latest.cpu.brand} · {latest.cpu.core_count} cores
          </p>
        </div>
        <div className="font-mono text-sm text-muted md:text-right">
          <div>uptime {formatUptime(latest.uptime_secs)}</div>
          <div>updated {timeAgo(latest.timestamp)}</div>
        </div>
      </div>

      <ServerActions key={probe.id} probe={probe} />

      <section className="space-y-3">
        <div className="flex flex-wrap items-center justify-end gap-4">
          <div className="mr-auto flex gap-1" role="group" aria-label="time range">
            {([null, "24h", "7d", "30d"] as const).map((r) => (
              <button key={r ?? "live"} onClick={() => setRange(r)} aria-pressed={range === r}
                className={range === r ? "btn btn-primary" : "btn"}>
                {r ?? "live"}
              </button>
            ))}
          </div>
          {!range && editingLayout && (
            <label className="flex items-center gap-2 font-mono text-xs text-muted">
              <input type="checkbox" checked={syncNetwork} onChange={(e) => setSyncNetwork(e.target.checked)} />
              same scale for download and upload
            </label>
          )}
          {!range && (
            <button onClick={() => setEditingLayout(!editingLayout)} aria-pressed={editingLayout} className="btn">
              {editingLayout ? "Done" : "Edit layout"}
            </button>
          )}
        </div>
        {range ? (
          <TrendView probeId={probe.id} range={range} />
        ) : (
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
        <MetricCard
          label="cpu"
          setting={graphs.cpu}
          onChange={editingLayout ? (change) => setGraph("cpu", change) : undefined}
          onClick={() => setOpenMetric("cpu")}
          pct={latest.cpu.global_usage_pct}
          value={`${latest.cpu.global_usage_pct.toFixed(1)}%`}
          sub={`load ${latest.load_average.one.toFixed(2)}`}
          series={[{ data: cpuHistory, color: severityColor(latest.cpu.global_usage_pct) }]}
          max={100}
        />
        <MetricCard
          label="memory"
          setting={graphs.memory}
          onChange={editingLayout ? (change) => setGraph("memory", change) : undefined}
          onClick={() => setOpenMetric("memory")}
          pct={memPct}
          value={`${memPct.toFixed(1)}%`}
          sub={formatBytes(latest.memory.used_bytes)}
          series={[{ data: memHistory, color: severityColor(memPct) }]}
          max={100}
        />
        <MetricCard
          label="disk (/)"
          setting={graphs.disk}
          onChange={editingLayout ? (change) => setGraph("disk", change) : undefined}
          onClick={() => setOpenMetric("disk")}
          pct={diskPct}
          value={`${diskPct.toFixed(1)}%`}
          sub={rootDisk ? formatBytes(rootDisk.available_bytes) + " free" : "—"}
          series={[{ data: diskHistory, color: severityColor(diskPct) }]}
          max={100}
        />
        <MetricCard
          label="network"
          setting={graphs.network}
          onChange={editingLayout ? (change) => setGraph("network", change) : undefined}
          onClick={() => setOpenMetric("network")}
          value={
            <span className="flex flex-wrap gap-x-4">
              <span className="text-info">↓ {formatBytes(rxHistory.at(-1) ?? 0)}/s</span>
              <span className="text-accent">↑ {formatBytes(txHistory.at(-1) ?? 0)}/s</span>
            </span>
          }
          sub={`${latest.network.length} interfaces`}
          mirror
          sync={syncNetwork}
          footer={
            <div className="tabular mt-2 flex flex-wrap justify-between gap-x-4 font-mono text-xs text-muted">
              <span>↓ top {formatBytes(Math.max(0, ...rxHistory))}/s · total {formatBytes(totalRx)}</span>
              <span>↑ top {formatBytes(Math.max(0, ...txHistory))}/s · total {formatBytes(totalTx)}</span>
            </div>
          }
          series={[
            { data: rxHistory, color: "var(--lg-info)" },
            { data: txHistory, color: "var(--lg-accent)" },
          ]}
        />
        </div>
        )}
      </section>

      {openMetric && (
        <MetricDetailModal
          metric={openMetric}
          history={history}
          onClose={() => setOpenMetric(null)}
        />
      )}
      {!!latest.temperatures?.length && (
        <section className="space-y-3">
          <h2 className="section-title">temperatures</h2>
          <ul className="flex flex-wrap gap-2">
            {latest.temperatures.map((t, i) => (
              <li key={`${t.label}-${i}`} className="badge tabular">{t.label} {t.celsius.toFixed(0)} °C</li>
            ))}
          </ul>
        </section>
      )}

      {!!latest.services?.length && <ServiceList services={latest.services} />}

      <section className="space-y-3">
        <h2 className="section-title">top processes</h2>
        <ProcessTable processes={latest.processes} />
      </section>

      <section className="space-y-3">
        <h2 className="section-title">disks</h2>
        <DiskList disks={latest.disks} />
      </section>
    </div>
  );
}
