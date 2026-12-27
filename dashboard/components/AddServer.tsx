"use client";

import { useEffect, useState } from "react";
import { apiBase, registerProbe } from "@/lib/api";
import { ProbeSummary } from "@/lib/types";

export function AddServer({ probes, onClose }: { probes: ProbeSummary[]; onClose: () => void }) {
  const [name, setName] = useState("");
  const [created, setCreated] = useState<{ id: string; token: string } | null>(null);
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const url = `${apiBase().replace(/\/+$/, "")}/api/ingest`;
  const command = created && `sudo ./deploy/install-probe.sh ${url} ${created.token}`;
  const local = /\/\/(localhost|127\.0\.0\.1)[:/]/.test(url);
  const online = probes.some((p) => p.id === created?.id && p.status === "online");

  const create = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      setCreated(await registerProbe(name));
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setBusy(false);
    }
  };

  // The clipboard is only available over HTTPS; the text can still be selected.
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(command!);
      setCopied(true);
    } catch {
      setError("Could not copy. Select the command and copy it by hand.");
    }
  };

  return (
    // No closing on a click outside: the key is only shown once.
    <div className="fixed inset-0 z-20 flex items-center justify-center bg-black/60 p-4">
      <div role="dialog" aria-modal="true" aria-label="Add server"
        className="card max-h-full w-full max-w-xl space-y-4 overflow-y-auto">
        <h2 className="label">add server</h2>
        {!created ? (
          <form onSubmit={create} className="flex flex-wrap gap-2">
            <input className="input min-w-0 flex-1" aria-label="server name" placeholder="name, e.g. minecraft"
              value={name} onChange={(e) => setName(e.target.value)} maxLength={64} autoFocus />
            <button className="btn btn-primary" disabled={busy || !name.trim()}>Create</button>
          </form>
        ) : (
          <>
            <p className="font-mono text-xs text-muted">
              Run this on the server you want to monitor, in a copy of the syshawk2 repo:
            </p>
            <pre className="overflow-x-auto whitespace-pre-wrap break-all border border-line p-3 font-mono text-xs select-all">{command}</pre>
            <button type="button" className="btn" onClick={copy}>{copied ? "✓ Copied" : "Copy"}</button>
            <p className="font-mono text-xs text-muted">
              The command contains the key. It is shown only now.
            </p>
            {local && (
              <p role="alert" className="font-mono text-xs text-danger">
                The address points to this computer only. Another server cannot reach it.
              </p>
            )}
            <p role="status" className={online ? "badge badge-ok" : "badge"}>
              {online ? `✓ ${name.trim()} is online` : "… waiting for the first report"}
            </p>
          </>
        )}
        {error && <p role="alert" className="font-mono text-sm text-danger">✕ {error}</p>}
        <div className="flex justify-end">
          <button type="button" className="btn" onClick={onClose}>{created ? "Done" : "Cancel"}</button>
        </div>
      </div>
    </div>
  );
}
