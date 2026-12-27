"use client";

import { useState } from "react";
import { MaintenanceWindow } from "@/lib/api";

const DAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

const clock = (start: number) =>
  `${String(Math.floor(start / 60)).padStart(2, "0")}:${String(start % 60).padStart(2, "0")}`;

const dayNames = (days: number[]) => (days.length === 7 ? "Daily" : days.map((d) => DAYS[d - 1]).join(", "));

/** Weekly quiet times for one server, or for everything when `server` is null. */
export function Maintenance({ server, windows, timezone, onChange }: {
  server: string | null;
  windows: MaintenanceWindow[];
  timezone: string;
  onChange: (windows: MaintenanceWindow[]) => void;
}) {
  const [days, setDays] = useState<number[]>([]);
  const [time, setTime] = useState("03:00");
  const [minutes, setMinutes] = useState(60);
  const ready = days.length > 0 && time !== "" && minutes >= 1 && minutes <= 1440;

  function add() {
    const [h, m] = time.split(":").map(Number);
    onChange([...windows, { server, days: [...days].sort(), start: h * 60 + m, minutes }]);
    setDays([]);
  }

  return (
    <>
      <h3 className="section-title">maintenance</h3>
      <p className="font-mono text-xs text-muted">
        No alarms {server ? "for this server" : "for any server or check"} during these times ({timezone}).
      </p>
      {windows.map((w, i) =>
        w.server !== server ? null : (
          <div key={i} className="flex items-center gap-2 font-mono text-sm">
            <span>{dayNames(w.days)} {clock(w.start)}, {w.minutes} min</span>
            <button type="button" className="btn ml-auto" aria-label="remove window"
              onClick={() => onChange(windows.filter((_, j) => j !== i))}>✕</button>
          </div>
        ),
      )}
      <div className="flex flex-wrap gap-3 font-mono text-sm">
        {DAYS.map((name, i) => (
          <label key={name} className="flex items-center gap-1">
            <input type="checkbox" checked={days.includes(i + 1)}
              onChange={(e) => setDays(e.target.checked ? [...days, i + 1] : days.filter((d) => d !== i + 1))} />
            {name}
          </label>
        ))}
      </div>
      <div className="flex flex-wrap items-center gap-2 font-mono text-sm">
        <input type="time" className="input" aria-label="start time" value={time} onChange={(e) => setTime(e.target.value)} />
        <input type="number" min={1} max={1440} className="input !w-24 text-right" aria-label="length in minutes"
          value={Number.isNaN(minutes) ? "" : minutes} onChange={(e) => setMinutes(e.target.valueAsNumber)} />
        min
        <button type="button" className="btn ml-auto" disabled={!ready} onClick={add}>Add window</button>
      </div>
    </>
  );
}
