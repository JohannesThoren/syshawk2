"use client";

import { useEffect, useState } from "react";

export type GraphId = "cpu" | "memory" | "disk" | "network";
export type GraphSize = "s" | "m" | "l";
export type GraphType = "area" | "line" | "bars";

export const SIZES: Record<GraphSize, { span: string; height: number }> = {
  s: { span: "sm:col-span-1", height: 48 },
  m: { span: "sm:col-span-2", height: 110 },
  l: { span: "sm:col-span-3", height: 220 },
};
export const TYPES: GraphType[] = ["area", "line", "bars"];

export interface GraphSetting {
  size: GraphSize;
  type: GraphType;
}

const DEFAULTS: Record<GraphId, GraphSetting> = {
  cpu: { size: "s", type: "area" },
  memory: { size: "s", type: "area" },
  disk: { size: "s", type: "area" },
  network: { size: "l", type: "area" },
};
const KEY = "graph-settings";

/** Per-browser graph settings. Storage may be unavailable or hold junk. */
export function useGraphSettings() {
  const [state, setState] = useState({ graphs: DEFAULTS, syncNetwork: true });

  useEffect(() => {
    try {
      const saved = JSON.parse(localStorage.getItem(KEY) ?? "{}");
      const graphs = { ...DEFAULTS };
      for (const id of Object.keys(DEFAULTS) as GraphId[]) {
        const { size, type } = saved?.graphs?.[id] ?? {};
        graphs[id] = {
          size: Object.hasOwn(SIZES, size) ? size : DEFAULTS[id].size,
          type: TYPES.includes(type) ? type : DEFAULTS[id].type,
        };
      }
      setState({ graphs, syncNetwork: saved?.syncNetwork !== false });
    } catch {}
  }, []);

  function save(next: typeof state) {
    setState(next);
    try {
      localStorage.setItem(KEY, JSON.stringify(next));
    } catch {}
  }

  return {
    ...state,
    setGraph: (id: GraphId, change: Partial<GraphSetting>) =>
      save({ ...state, graphs: { ...state.graphs, [id]: { ...state.graphs[id], ...change } } }),
    setSyncNetwork: (syncNetwork: boolean) => save({ ...state, syncNetwork }),
  };
}
