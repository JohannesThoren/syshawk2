"use client";

import { FormEvent, useEffect, useState } from "react";
import { AlertLimits, fetchAlerts, saveAlerts } from "@/lib/api";

const FIELDS: { key: keyof AlertLimits; label: string; min: number; max: number }[] = [
  { key: "cpu_pct", label: "CPU (%)", min: 1, max: 100 },
  { key: "mem_pct", label: "Memory (%)", min: 1, max: 100 },
  { key: "disk_pct", label: "Disk (%)", min: 1, max: 100 },
  { key: "after_secs", label: "Over the limit for (seconds)", min: 0, max: 86400 },
  { key: "offline_secs", label: "Offline after (seconds)", min: 30, max: 86400 },
];

export function AlertSettings({ onClose }: { onClose: () => void }) {
  const [limits, setLimits] = useState<AlertLimits | null>(null);
  const [mail, setMail] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    fetchAlerts()
      .then((c) => {
        setLimits(c.limits);
        setMail(c.mail_enabled);
      })
      .catch((e) => setError(e.message));
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  async function submit(e: FormEvent) {
    e.preventDefault();
    if (!limits) return;
    setSaving(true);
    setError(null);
    try {
      await saveAlerts(limits);
      onClose();
    } catch (err) {
      setError((err as Error).message);
      setSaving(false);
    }
  }

  return (
    <div className="fixed inset-0 z-20 flex items-center justify-center bg-black/60 p-4" onClick={onClose}>
      <form
        role="dialog"
        aria-modal="true"
        aria-label="Alarm limits"
        onSubmit={submit}
        onClick={(e) => e.stopPropagation()}
        className="card flex max-h-full w-full max-w-sm flex-col gap-3 overflow-y-auto"
      >
        <h2 className="section-title">alarm limits</h2>
        {!mail && (
          <p className="font-mono text-xs text-muted">
            Mail is off: set ALERT_MAILER_URL on the server to get alarms.
          </p>
        )}
        {limits &&
          FIELDS.map((f) => (
            <label key={f.key} className="flex items-center justify-between gap-3 font-mono text-sm">
              {f.label}
              <input
                type="number"
                required
                min={f.min}
                max={f.max}
                className="input !w-28 text-right"
                value={Number.isNaN(limits[f.key]) ? "" : limits[f.key]}
                onChange={(e) => setLimits({ ...limits, [f.key]: e.target.valueAsNumber })}
              />
            </label>
          ))}
        {error && <p role="alert" className="font-mono text-sm text-danger">✕ {error}</p>}
        <div className="flex justify-end gap-2">
          <button type="button" className="btn" onClick={onClose}>Cancel</button>
          <button type="submit" className="btn btn-primary" disabled={!limits || saving}>Save</button>
        </div>
      </form>
    </div>
  );
}
