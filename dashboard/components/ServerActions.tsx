"use client";

import { useState } from "react";
import { removeProbe, renameProbe, silenceProbe } from "@/lib/api";
import { ProbeSummary } from "@/lib/types";

/** Silence, rename and remove. The list refreshes by itself afterwards. */
export function ServerActions({ probe }: { probe: ProbeSummary }) {
  const [error, setError] = useState<string | null>(null);
  const run = (action: Promise<void>) =>
    action.then(() => setError(null)).catch((e: Error) => setError(e.message));

  const rename = () => {
    const name = window.prompt("New name", probe.name)?.trim();
    if (name && name !== probe.name) run(renameProbe(probe.id, name));
  };
  const remove = () => {
    if (window.confirm(`Remove ${probe.name}? Its history is deleted and its key stops working.`)) {
      run(removeProbe(probe.id));
    }
  };

  return (
    <div className="flex flex-wrap items-center gap-2">
      {probe.silenced_until ? (
        <>
          <span className="badge badge-warn">
            silenced until {new Date(probe.silenced_until).toLocaleString("sv-SE").slice(0, 16)}
          </span>
          <button type="button" className="btn" onClick={() => run(silenceProbe(probe.id, 0))}>Unsilence</button>
        </>
      ) : (
        <select className="input" aria-label="silence alarms" value=""
          onChange={(e) => run(silenceProbe(probe.id, Number(e.target.value)))}>
          <option value="" disabled>Silence alarms…</option>
          <option value="60">1 hour</option>
          <option value="240">4 hours</option>
          <option value="1440">24 hours</option>
        </select>
      )}
      <button type="button" className="btn" onClick={rename}>Rename</button>
      <button type="button" className="btn" onClick={remove}>Remove</button>
      {error && <span role="alert" className="font-mono text-xs text-danger">✕ {error}</span>}
    </div>
  );
}
