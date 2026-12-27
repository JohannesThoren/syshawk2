"use client";

import { useEffect, useState } from "react";

export type GraphId = "cpu" | "memory" | "disk" | "network";
export type GraphSize = "s" | "m" | "l";

export const SIZES: Record<GraphSize, { span: string; height: number }> = {
  s: { span: "sm:col-span-1", height: 48 },
  m: { span: "sm:col-span-2", height: 110 },
  l: { span: "sm:col-span-3", height: 220 },
};

const DEFAULTS: Record<GraphId, GraphSize> = { cpu: "s", memory: "s", disk: "s", network: "l" };
const KEY = "graph-sizes";

/** Per-browser graph sizes. Storage may be unavailable or hold junk. */
export function useGraphSizes() {
  const [sizes, setSizes] = useState(DEFAULTS);

  useEffect(() => {
    try {
      const saved = JSON.parse(localStorage.getItem(KEY) ?? "{}");
      const next = { ...DEFAULTS };
      for (const id of Object.keys(DEFAULTS) as GraphId[]) {
        if (Object.hasOwn(SIZES, saved?.[id])) next[id] = saved[id];
      }
      setSizes(next);
    } catch {}
  }, []);

  function setSize(id: GraphId, size: GraphSize) {
    const next = { ...sizes, [id]: size };
    setSizes(next);
    try {
      localStorage.setItem(KEY, JSON.stringify(next));
    } catch {}
  }

  return { sizes, setSize };
}
