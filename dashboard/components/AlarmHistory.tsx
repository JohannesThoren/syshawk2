"use client";

import { useEffect, useState } from "react";
import { AlarmEvent, fetchAlarmHistory } from "@/lib/api";

const BADGE = { critical: "badge badge-danger", warning: "badge badge-warn", ok: "badge badge-ok" };

export function AlarmHistory({ onClose }: { onClose: () => void }) {
  const [events, setEvents] = useState<AlarmEvent[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const load = () =>
      fetchAlarmHistory()
        .then((data) => { setEvents(data); setError(null); })
        .catch((e: Error) => setError(e.message));
    load();
    const timer = setInterval(load, 10_000);
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => {
      clearInterval(timer);
      window.removeEventListener("keydown", onKey);
    };
  }, [onClose]);

  return (
    <div className="fixed inset-0 z-20 flex items-center justify-center bg-black/60 p-4"
      onClick={(e) => e.target === e.currentTarget && onClose()}>
      <div role="dialog" aria-modal="true" aria-label="Alarm history"
        className="card flex max-h-full w-full max-w-2xl flex-col gap-4">
        <div className="flex items-center justify-between">
          <h2 className="label">alarm history</h2>
          <button type="button" className="btn" onClick={onClose}>Close</button>
        </div>
        {error && <p role="alert" className="font-mono text-sm text-danger">✕ {error}</p>}
        {events?.length === 0 && <p className="font-mono text-sm text-muted">No alarms yet.</p>}
        <ul className="min-h-0 space-y-2 overflow-y-auto">
          {events?.map((e, i) => (
            <li key={`${e.time}-${i}`} className="flex flex-wrap items-baseline gap-x-3 border-b border-line pb-2 font-mono text-xs">
              <span className="tabular text-muted">{new Date(e.time).toLocaleString("sv-SE")}</span>
              <span className={BADGE[e.status]}>{e.status}</span>
              <span className="min-w-0 break-words">{e.message}</span>
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}
