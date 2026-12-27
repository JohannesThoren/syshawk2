"use client";

import { FormEvent, useEffect, useState } from "react";
import { AlertKind, AlertRule, AlertSettingsData, fetchAlerts, saveAlerts, MessageText, testAlerts } from "@/lib/api";
import { Maintenance } from "@/components/Maintenance";
import { inherit, isOwn, ruleFor, setRecipients, setRule, Target } from "@/lib/alertRules";
import { ProbeSummary } from "@/lib/types";

const KINDS: { kind: AlertKind; label: string; unit: string; max: number }[] = [
  { kind: "cpu", label: "CPU", unit: "%", max: 100 },
  { kind: "memory", label: "Memory", unit: "%", max: 100 },
  { kind: "swap", label: "Swap", unit: "%", max: 100 },
  { kind: "load", label: "Load", unit: "%", max: 1000 },
  { kind: "network_down", label: "Download", unit: "MB/s", max: 100000 },
  { kind: "network_up", label: "Upload", unit: "MB/s", max: 100000 },
  { kind: "temperature", label: "Temperature", unit: "°C", max: 120 },
  { kind: "disk", label: "Disks", unit: "%", max: 100 },
  { kind: "disk_full", label: "Disk full within", unit: "days", max: 365 },
  { kind: "offline", label: "Offline", unit: "", max: 0 },
];

interface Row {
  target: Target;
  label: string;
  unit: string;
  max: number;
}

const number = (v: number | undefined) => (v === undefined || Number.isNaN(v) ? "" : v);

export function AlertSettings({ probes, onClose }: { probes: ProbeSummary[]; onClose: () => void }) {
  const [settings, setSettings] = useState<AlertSettingsData | null>(null);
  const [server, setServer] = useState<string>("");
  const [configured, setConfigured] = useState({ mail: true, webhook: true });
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [process, setProcess] = useState("");
  const [texts, setTexts] = useState<MessageText[]>([]);

  const [timezone, setTimezone] = useState("");
  const [tested, setTested] = useState<string | null>(null);
  const [testing, setTesting] = useState(false);

  async function sendTest() {
    setTesting(true);
    setTested(null);
    try {
      const sent = await testAlerts();
      setTested(sent.length
        ? sent.map((t) => `${t.channel}: ${t.error ?? "sent"}`).join(" · ")
        : "No mail or webhook is set up.");
    } catch (err) {
      setTested((err as Error).message);
    }
    setTesting(false);
  }

  useEffect(() => {
    fetchAlerts()
      .then((c) => {
        setSettings(c.settings);
        setConfigured({ mail: c.mail_configured, webhook: c.webhook_configured });
        setTexts(c.message_texts);
        setTimezone(c.timezone);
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
  const watched = Object.keys((id && settings?.servers[id]?.processes) || {});
  const rows: Row[] = [
    ...KINDS.map((k) => ({ ...k, target: { kind: k.kind } as Target })),
    ...mounts.map((d) => ({ target: { mount: d.mount_point } as Target, label: d.mount_point, unit: "%", max: 100 })),
    ...watched.map((p) => ({ target: { process: p } as Target, label: p, unit: "", max: 0 })),
  ];

  function addProcess() {
    const name = process.trim();
    if (!settings || !id || !name) return;
    const target = { process: name };
    setSettings(setRule(settings, id, target, ruleFor(settings, id, target)));
    setProcess("");
  }

  function row({ target, label, unit, max }: Row) {
    if (!settings) return null;
    const rule = ruleFor(settings, id, target);
    const own = id ? isOwn(settings, id, target) : true;
    const offline = "kind" in target && target.kind === "offline";
    const watch = "process" in target;
    const change = (part: Partial<AlertRule>) =>
      setSettings(setRule(settings, id, target, { ...rule, ...part }));

    return (
      <div
        key={`${server}:${watch ? "process " : ""}${label}`}
        className={`flex flex-wrap items-center gap-2 font-mono text-sm ${own ? "" : "text-muted"}`}
      >
        <label className="flex w-full items-center gap-2 break-all">
          <input type="checkbox" checked={rule.enabled} onChange={(e) => change({ enabled: e.target.checked })} />
          {watch && !label.includes(":") ? `process ${label}` : label}
          {unit && <span className="text-muted">({unit})</span>}
        </label>
        {unit && (
          <>
            <input type="number" min={1} max={max} step="any" className={`input !w-24 text-right ${unit === "days" ? "invisible" : ""}`}
              placeholder="warn" aria-label={`${label} warning limit`} disabled={!rule.enabled}
              value={number(rule.warn)}
              onChange={(e) => change({ warn: e.target.value === "" ? undefined : e.target.valueAsNumber })} />
            <input type="number" required min={1} max={max} step="any" className="input !w-24 text-right"
              aria-label={`${label} critical limit`} disabled={!rule.enabled}
              value={number(rule.limit)} onChange={(e) => change({ limit: e.target.valueAsNumber })} />
          </>
        )}
        <label className="ml-auto flex items-center gap-1">
          <input type="number" required min={offline ? 30 : 0} max={86400} className="input !w-24 text-right"
            aria-label={`${label} time in seconds`} disabled={!rule.enabled}
            value={number(rule.after_secs)} onChange={(e) => change({ after_secs: e.target.valueAsNumber })} />
          s
        </label>
        {id && (
          <button type="button" className="btn" disabled={!own}
            title={watch ? "Stop watching" : "Use the default again"}
            aria-label={`${watch ? "remove" : "reset"} ${label}`}
            onClick={() => setSettings(inherit(settings, id, target))}>
            {watch ? "✕" : "↺"}
          </button>
        )}
      </div>
    );
  }

  const recipients = (id ? settings?.servers[id]?.recipients : settings?.mail.recipients) ?? [];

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
        {settings &&
          (["mail", "webhook"] as const).map((channel) => (
            <label key={channel} className="flex items-center gap-2 font-mono text-sm">
              <input type="checkbox" checked={settings[channel].enabled}
                onChange={(e) =>
                  setSettings({ ...settings, [channel]: { ...settings[channel], enabled: e.target.checked } })
                } />
              {channel === "mail" ? "Send mail" : "Send webhook"}
              {!configured[channel] && (
                <span className="text-muted">
                  (not set up: {channel === "mail" ? "ALERT_MAILER_URL" : "ALERT_WEBHOOK_URL"})
                </span>
              )}
            </label>
          ))}
        <button type="button" className="btn self-start" disabled={testing} onClick={sendTest}
          title="Uses the saved recipients and texts">
          {testing ? "Sending…" : "Send test"}
        </button>
        {tested && <p role="status" className="break-all font-mono text-xs text-muted">{tested}</p>}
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
          Each alarm has a warning limit (leave empty for none), a critical limit and how long
          before mailing. Load is per core: 100% means every core is busy.
          {id ? " Grey rows follow the default; change one to give this server its own." : ""}
        </p>
        {rows.map(row)}
        {id && (
          <div className="flex gap-2">
            <input className="input min-w-0 flex-1 font-mono" placeholder="nginx, service:nginx or docker:web"
              aria-label="process, service or container to watch" maxLength={64} value={process}
              onChange={(e) => setProcess(e.target.value)}
              onKeyDown={(e) => {
                if (e.key !== "Enter") return;
                e.preventDefault();
                addProcess();
              }} />
            <button type="button" className="btn" onClick={addProcess}>Watch</button>
          </div>
        )}
        {settings && (
          <>
            <h3 className="section-title">mail</h3>
            <input key={server} className="input font-mono" aria-label="recipients"
              placeholder={id ? "recipients (empty = default)" : "recipients (empty = ALERT_TO)"}
              defaultValue={recipients.join(", ")}
              onChange={(e) =>
                setSettings(setRecipients(settings, id,
                  e.target.value.split(",").map((a) => a.trim()).filter(Boolean)))
              } />
            {!id && (
              <>
                <label className="flex items-center gap-2 font-mono text-sm">
                  <input type="checkbox" checked={settings.mail.send_ok}
                    onChange={(e) => setSettings({ ...settings, mail: { ...settings.mail, send_ok: e.target.checked } })} />
                  Mail when something recovers
                </label>
                <label className="flex items-center gap-2 font-mono text-sm">
                  Remind every
                  <input type="number" required min={0} max={10080} className="input !w-24 text-right"
                    aria-label="reminder in minutes"
                    value={number(settings.mail.remind_after_secs / 60)}
                    onChange={(e) => setSettings({ ...settings, mail: { ...settings.mail, remind_after_secs: e.target.valueAsNumber * 60 } })} />
                  min (0 = never)
                </label>
              </>
            )}
          </>
        )}
        {settings && (
          <Maintenance key={server} server={id} timezone={timezone} windows={settings.maintenance ?? []}
            onChange={(maintenance) => setSettings({ ...settings, maintenance })} />
        )}
        {settings && !id && (
          <details>
            <summary className="section-title cursor-pointer">message texts</summary>
            <p className="my-2 font-mono text-xs text-muted">
              Leave a field empty for the built-in text. Placeholders: {"{level} {server} {name} {value} {unit} {limit} {detail} {days} {message} {count}"}
            </p>
            <div className="flex flex-col gap-2">
              {texts.map((t) => (
                <label key={t.key} className="flex flex-col gap-1 font-mono text-xs">
                  {t.label}
                  <input className="input font-mono" maxLength={200} placeholder={t.default}
                    value={settings.texts?.[t.key] ?? ""}
                    onChange={(e) => {
                      const next = { ...settings.texts, [t.key]: e.target.value };
                      if (!e.target.value) delete next[t.key];
                      setSettings({ ...settings, texts: next });
                    }} />
                </label>
              ))}
            </div>
          </details>
        )}
        {error && <p role="alert" className="font-mono text-sm text-danger">✕ {error}</p>}
        <div className="flex justify-end gap-2">
          <button type="button" className="btn" onClick={onClose}>Cancel</button>
          <button type="submit" className="btn btn-primary" disabled={!settings || saving}>Save</button>
        </div>
      </form>
    </div>
  );
}
