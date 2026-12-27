"use client";

import { ProbeSummary } from "@/lib/types";
import { StatusBadge } from "./StatusBadge";
import { UsageBar } from "./UsageBar";
import { timeAgo } from "@/lib/api";

export function ServerList({
  probes,
  selectedId,
  onSelect,
}: {
  probes: ProbeSummary[];
  selectedId: string | null;
  onSelect: (id: string) => void;
}) {
  const sorted = [...probes].sort((a, b) => a.name.localeCompare(b.name));

  return (
    <div className="flex flex-col">
      {sorted.map((p) => {
        const cpu = p.latest?.cpu.global_usage_pct ?? null;
        const mem = p.latest
          ? (p.latest.memory.used_bytes / p.latest.memory.total_bytes) * 100
          : null;
        const active = p.id === selectedId;

        return (
          <button
            key={p.id}
            onClick={() => onSelect(p.id)}
            aria-current={active ? "true" : undefined}
            className={`cursor-pointer border-b border-l-2 border-b-line px-4 py-3 text-left hover:bg-surface ${
              active ? "border-l-accent bg-surface" : "border-l-transparent"
            }`}
          >
            <div className="flex items-center justify-between gap-2">
              <span className="truncate font-mono font-bold">
                {p.name}
              </span>
              <StatusBadge status={p.status} />
            </div>
            <div className="mt-1 text-xs text-muted font-mono tabular">
              {p.status === "offline"
                ? `last seen ${timeAgo(p.last_seen)}`
                : p.hostname ?? "—"}
            </div>

            {cpu !== null && mem !== null && (
              <div className="mt-2.5 space-y-1.5">
                <div className="flex items-center gap-2">
                  <span className="text-xs w-8 text-muted font-mono">
                    CPU
                  </span>
                  <UsageBar pct={cpu} />
                  <span className="text-xs w-9 text-right text-muted font-mono tabular">
                    {cpu.toFixed(0)}%
                  </span>
                </div>
                <div className="flex items-center gap-2">
                  <span className="text-xs w-8 text-muted font-mono">
                    MEM
                  </span>
                  <UsageBar pct={mem} />
                  <span className="text-xs w-9 text-right text-muted font-mono tabular">
                    {mem.toFixed(0)}%
                  </span>
                </div>
              </div>
            )}
          </button>
        );
      })}
      {sorted.length === 0 && (
        <div className="px-4 py-8 text-sm text-muted">
          No probes registered yet.
        </div>
      )}
    </div>
  );
}
