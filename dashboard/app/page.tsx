"use client";

import { useCallback, useEffect, useState } from "react";
import { useProbes } from "@/lib/useProbes";
import { useAuth } from "@/lib/useAuth";
import { ServerList } from "@/components/ServerList";
import { ServerDetail } from "@/components/ServerDetail";
import { LoginScreen } from "@/components/LoginScreen";
import { ThemeToggle } from "@/components/ThemeToggle";
import { AddServer } from "@/components/AddServer";
import { AlertSettings } from "@/components/AlertSettings";
import { AlarmHistory } from "@/components/AlarmHistory";
import { Checks } from "@/components/Checks";

export default function Home() {
  const { me, loginError, loggingIn, login, logout } = useAuth();
  const authed = !!me;

  if (me === undefined) {
    return (
      <div className="flex h-screen items-center justify-center font-mono text-sm text-muted">
        Loading…
      </div>
    );
  }

  if (!authed) {
    return <LoginScreen onLogin={login} error={loginError} loading={loggingIn} />;
  }

  return <Dashboard username={me.username} onLogout={logout} />;
}

function Dashboard({
  username,
  onLogout,
}: {
  username: string;
  onLogout: () => void;
}) {
  const { probes, connected, error } = useProbes();
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [showAlerts, setShowAlerts] = useState(false);
  const closeAlerts = useCallback(() => setShowAlerts(false), []);
  const [showHistory, setShowHistory] = useState(false);
  const closeHistory = useCallback(() => setShowHistory(false), []);
  const [showChecks, setShowChecks] = useState(false);
  const closeChecks = useCallback(() => setShowChecks(false), []);
  const [adding, setAdding] = useState(false);
  const closeAdding = useCallback(() => setAdding(false), []);

  useEffect(() => {
    if (probes.length > 0 && !probes.some((p) => p.id === selectedId)) {
      setSelectedId(probes[0].id);
    }
  }, [probes, selectedId]);

  const selected = probes.find((p) => p.id === selectedId) ?? null;

  return (
    <div className="flex h-dvh flex-col">
      <header className="nav !flex-wrap !gap-3 !py-3">
        <strong>
          shawk<span className="text-accent">.</span>
        </strong>
        <span className={connected ? "badge badge-ok" : "badge badge-danger"}>
          {connected ? "✓ live" : "↻ reconnecting"}
        </span>
        <span className="ml-auto hidden text-muted sm:inline">{username}</span>
        <span className="ml-auto sm:ml-0"><ThemeToggle /></span>
        <button onClick={() => setShowAlerts(true)} className="btn">Alarms</button>
        <button onClick={() => setShowChecks(true)} className="btn">Checks</button>
        <button onClick={() => setShowHistory(true)} className="btn">Log</button>
        <button onClick={onLogout} className="btn">Sign out</button>
      </header>
      {showAlerts && <AlertSettings probes={probes} onClose={closeAlerts} />}

      {showHistory && <AlarmHistory onClose={closeHistory} />}

      {showChecks && <Checks onClose={closeChecks} />}

      {adding && <AddServer probes={probes} onClose={closeAdding} />}

      <div className="flex min-h-0 flex-1 flex-col md:flex-row">
        <aside className="max-h-56 shrink-0 overflow-y-auto border-b border-line md:max-h-none md:w-72 md:border-r md:border-b-0">
          <ServerList probes={probes} selectedId={selectedId} onSelect={setSelectedId} />
          <div className="p-3">
            <button onClick={() => setAdding(true)} className="btn w-full">+ Add server</button>
          </div>
        </aside>

        <main className="min-h-0 flex-1 overflow-y-auto">
          {error ? (
            <div role="alert" className="flex h-full items-center justify-center p-6 font-mono text-sm text-danger">
              ✕ Couldn&apos;t reach the server: {error}
            </div>
          ) : selected ? (
            <ServerDetail probe={selected} />
          ) : (
            <div className="flex h-full items-center justify-center font-mono text-sm text-muted">
              No server selected.
            </div>
          )}
        </main>
      </div>
    </div>
  );
}
