"use client";

import { FormEvent, useState } from "react";

export function LoginScreen({
  onLogin,
  error,
  loading,
}: {
  onLogin: (username: string, password: string) => void;
  error: string | null;
  loading: boolean;
}) {
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");

  function handleSubmit(e: FormEvent) {
    e.preventDefault();
    onLogin(username, password);
  }

  return (
    <main className="flex min-h-screen items-center justify-center p-4">
      <form onSubmit={handleSubmit} className="card w-full max-w-xs space-y-4 !p-6">
        <div>
          <h1>
            shawk<span className="text-accent">.</span>
          </h1>
          <p className="text-sm text-muted">Sign in with your server account.</p>
        </div>
        <div>
          <label className="label" htmlFor="username">username</label>
          <input id="username" autoFocus autoComplete="username" value={username}
            onChange={(e) => setUsername(e.target.value)} className="input font-mono" />
        </div>
        <div>
          <label className="label" htmlFor="password">password</label>
          <input id="password" type="password" autoComplete="current-password" value={password}
            onChange={(e) => setPassword(e.target.value)} className="input font-mono" />
        </div>
        {error && (
          <p role="alert" className="font-mono text-xs text-danger">✕ {error}</p>
        )}
        <button type="submit" disabled={loading || !username || !password} className="btn btn-primary w-full">
          {loading ? "Signing in…" : "Sign in"}
        </button>
      </form>
    </main>
  );
}
