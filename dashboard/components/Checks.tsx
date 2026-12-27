"use client";

import { useCallback, useEffect, useState } from "react";
import { addCheck, Check, fetchChecks, pingUrl, removeCheck } from "@/lib/api";

export function Checks({ onClose }: { onClose: () => void }) {
  const [checks, setChecks] = useState<Check[]>([]);
  const [name, setName] = useState("");
  const [kind, setKind] = useState<Check["kind"]>("http");
  const [target, setTarget] = useState("");
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(
    () => fetchChecks().then(setChecks).catch((e: Error) => setError(e.message)),
    []
  );
  useEffect(() => {
    load();
    const timer = setInterval(load, 5_000);
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => {
      clearInterval(timer);
      window.removeEventListener("keydown", onKey);
    };
  }, [load, onClose]);

  const run = (action: Promise<void>, done?: () => void) =>
    action
      .then(() => { setError(null); done?.(); return load(); })
      .catch((e: Error) => setError(e.message));

  return (
    <div className="fixed inset-0 z-20 flex items-center justify-center bg-black/60 p-4"
      onClick={(e) => e.target === e.currentTarget && onClose()}>
      <div role="dialog" aria-modal="true" aria-label="Checks"
        className="card flex max-h-full w-full max-w-2xl flex-col gap-4">
        <div className="flex items-center justify-between">
          <h2 className="label">checks</h2>
          <button type="button" className="btn" onClick={onClose}>Close</button>
        </div>
        <form className="flex flex-wrap gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            run(addCheck({ name, kind, target }), () => { setName(""); setTarget(""); });
          }}>
          <input className="input min-w-0 flex-1" aria-label="check name" placeholder="name" maxLength={64}
            value={name} onChange={(e) => setName(e.target.value)} />
          <select className="input" aria-label="check type" value={kind} onChange={(e) => setKind(e.target.value as Check["kind"])}>
            <option value="http">http(s)</option>
            <option value="tcp">port</option>
            <option value="job">job</option>
          </select>
          <input className="input w-full min-w-0" aria-label="address"
            placeholder={{ http: "https://example.com", tcp: "host:port", job: "must ping every, e.g. 25h" }[kind]}
            value={target} onChange={(e) => setTarget(e.target.value)} />
          <button className="btn btn-primary" disabled={!name.trim() || !target.trim()}>Add</button>
        </form>
        {error && <p role="alert" className="font-mono text-sm text-danger">✕ {error}</p>}
        <ul className="min-h-0 space-y-2 overflow-y-auto">
          {checks.map((c) => (
            <li key={c.id} className="flex flex-wrap items-center gap-x-3 gap-y-1 border-b border-line pb-2 font-mono text-xs">
              <span className={!c.result ? "badge" : c.result.ok ? "badge badge-ok" : "badge badge-danger"}>
                {!c.result ? "… waiting" : c.result.ok ? "✓ up" : "✕ down"}
              </span>
              <strong>{c.name}</strong>
              <span className="min-w-0 break-all text-muted">{c.kind === "job" ? `every ${c.target}` : c.target}</span>
              <span className="text-muted">
                {c.kind === "job" && c.result && !c.result.ok ? "no ping in time" : c.result?.detail}
                {c.result?.cert_days != null && ` · certificate ${c.result.cert_days} days`}
              </span>
              <button type="button" className="btn ml-auto"
                onClick={() => window.confirm(`Remove the check ${c.name}?`) && run(removeCheck(c.id))}>
                Remove
              </button>
              {c.token && (
                <code className="w-full select-all break-all text-muted">{pingUrl(c.token)}</code>
              )}
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}
