"use client";

import { FormEvent, useEffect, useState } from "react";
import { AlertRule, AlertSettingsData, fetchAlerts, saveAlerts } from "@/lib/api";
import { inherit, isOwn, ruleFor, setRule, Target } from "@/lib/alertRules";
import { ProbeSummary } from "@/lib/types";

const KINDS: { target: Target; label: string }[] = [
  { target: { kind: "cpu" }, label: "CPU" },
  { target: { kind: "memory" }, label: "Memory" },
  { target: { kind: "disk" }, label: "Disks" },
  { target: { kind: "offline" }, label: "Offline" },
];

export function AlertSettings({ probes, onClose }: { probes: ProbeSummary[]; onClose: () => void }) {
  const [settings, setSettings] = useState<AlertSettingsData | null>(null);
  const [server, setServer] = useState<string>("");
  const [mail, setMail] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    fetchAlerts()
      .then((c) => {
        setSettings(c.settings);
        setMail(c.mail_enabled);
      })
      .catch((e) => setError(e.message));
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  async function submit(e: FormEvent) {
    e.preventDefault();
    if (!settings) return;
    setSaving(true);
    setError(null);
    try {
      await saveAlerts(settings);
      onClose();
    } catch (err) {
      setError((err as Error).message);
      setSaving(false);
    }
  }

  const id = server || null;
  const mounts = probes.find((p) => p.id === id)?.latest?.disks.filter((d) => !d.is_removable) ?? [];
  const rows = [
    ...KINDS,
    ...mounts.map((d) => ({ target: { mount: d.mount_point } as Target, label: d.mount_point })),
  ];

  function row({ target, label }: { target: Target; label: string }) {
    if (!settings) return null;
    const rule = ruleFor(settings, id, target);
    const own = id ? isOwn(settings, id, target) : true;
    const offline = "kind" in target && target.kind === "offline";
    const change = (part: Partial<AlertRule>) =>
      setSettings(setRule(settings, id, target, { ...rule, ...part }));
    const number = (v: number) => (Number.isNaN(v) ? "" : v);

    return (
      <div
        key={`${server}:${label}`}
        className={`flex flex-wrap items-center gap-2 font-mono text-sm ${own ? "" : "text-muted"}`}
      >
        <label className="flex min-w-28 flex-1 items-center gap-2 break-all">
          <input type="checkbox" checked={rule.enabled} onChange={(e) => change({ enabled: e.target.checked })} />
          {label}
        </label>
        {offline ? (
          <span className="w-24" />
        ) : (
          <label className="flex items-center gap-1">
            <input type="number" required min={1} max={100} className="input !w-20 text-right"
              aria-label={`${label} limit in percent`} disabled={!rule.enabled}
              value={number(rule.limit)} onChange={(e) => change({ limit: e.target.valueAsNumber })} />
            %
          </label>
        )}
        <label className="flex items-center gap-1">
          <input type="number" required min={offline ? 30 : 0} max={86400} className="input !w-24 text-right"
            aria-label={`${label} time in seconds`} disabled={!rule.enabled}
            value={number(rule.after_secs)} onChange={(e) => change({ after_secs: e.target.valueAsNumber })} />
          s
        </label>
        {id && (
          <button type="button" className="btn" disabled={!own} title="Use the default again"
            aria-label={`reset ${label}`} onClick={() => setSettings(inherit(settings, id, target))}>
            ↺
          </button>
        )}
      </div>
    );
  }

  return (
    <div className="fixed inset-0 z-20 flex items-center justify-center bg-black/60 p-4" onClick={onClose}>
      <form
        role="dialog"
        aria-modal="true"
        aria-label="Alarm settings"
        onSubmit={submit}
        onClick={(e) => e.stopPropagation()}
        className="card flex max-h-full w-full max-w-lg flex-col gap-3 overflow-y-auto"
      >
        <h2 className="section-title">alarms</h2>
        {!mail && (
          <p className="font-mono text-xs text-muted">
            Mail is off: set ALERT_MAILER_URL on the server to get alarms.
          </p>
        )}
        <select className="input font-mono" aria-label="server" value={server} onChange={(e) => setServer(e.target.value)}>
          <option value="">All servers (default)</option>
          {probes.map((p) => (
            <option key={p.id} value={p.id}>
              {p.name}
              {settings?.servers[p.id] ? " *" : ""}
            </option>
          ))}
        </select>
        <p className="font-mono text-xs text-muted">
          Checked = alarm on. Percent is the limit, seconds is how long before mailing.
          {id ? " Grey rows follow the default; change one to give this server its own." : ""}
        </p>
        {rows.map(row)}
        {error && <p role="alert" className="font-mono text-sm text-danger">✕ {error}</p>}
        <div className="flex justify-end gap-2">
          <button type="button" className="btn" onClick={onClose}>Cancel</button>
          <button type="submit" className="btn btn-primary" disabled={!settings || saving}>Save</button>
        </div>
      </form>
    </div>
  );
}
