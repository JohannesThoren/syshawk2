import { ProbeSummary, Snapshot } from "./types";

const API_URL = process.env.NEXT_PUBLIC_API_URL || "http://localhost:8080";

export function apiBase() {
  return API_URL;
}

export function wsUrl() {
  return API_URL.replace(/^http/, "ws") + "/api/ws";
}

export async function fetchProbes(): Promise<ProbeSummary[]> {
  const res = await fetch(`${API_URL}/api/probes`, {
    cache: "no-store",
    credentials: "include",
  });
  if (!res.ok) throw new Error(`failed to fetch probes: ${res.status}`);
  return res.json();
}

export async function fetchHistory(probeId: string): Promise<Snapshot[]> {
  const res = await fetch(`${API_URL}/api/probes/${probeId}/history`, {
    cache: "no-store",
    credentials: "include",
  });
  if (!res.ok) throw new Error(`failed to fetch history: ${res.status}`);
  return res.json();
}

export async function registerProbe(name: string): Promise<{ id: string; token: string }> {
  const res = await fetch(`${API_URL}/api/dashboard/probes`, {
    method: "POST",
    credentials: "include",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ name }),
  });
  if (res.status === 400) throw new Error("Use a name of 1 to 64 characters.");
  if (!res.ok) throw new Error(`failed to add the server: ${res.status}`);
  return res.json();
}

export interface Me {
  username: string;
}

export async function fetchMe(): Promise<Me | null> {
  const res = await fetch(`${API_URL}/api/auth/me`, {
    cache: "no-store",
    credentials: "include",
  });
  if (res.status === 401) return null;
  if (!res.ok) throw new Error(`failed to check session: ${res.status}`);
  return res.json();
}

export async function login(username: string, password: string): Promise<Me> {
  const res = await fetch(`${API_URL}/api/auth/login`, {
    method: "POST",
    credentials: "include",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ username, password }),
  });
  if (res.status === 429) {
    throw new Error("Too many failed attempts. Try again in 15 minutes.");
  }
  if (!res.ok) {
    throw new Error("Incorrect username/password, or not authorized.");
  }
  return res.json();
}

export async function logout(): Promise<void> {
  await fetch(`${API_URL}/api/auth/logout`, {
    method: "POST",
    credentials: "include",
  });
}

export function formatBytes(bytes: number): string {
  if (bytes < 1) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB", "PB", "EB"];
  const i = Math.min(
    Math.floor(Math.log(bytes) / Math.log(1024)),
    units.length - 1
  );
  const value = bytes / Math.pow(1024, i);
  return `${value.toFixed(i === 0 ? 0 : 1)} ${units[i]}`;
}

export function formatUptime(secs: number): string {
  const days = Math.floor(secs / 86400);
  const hours = Math.floor((secs % 86400) / 3600);
  const mins = Math.floor((secs % 3600) / 60);
  if (days > 0) return `${days}d ${hours}h`;
  if (hours > 0) return `${hours}h ${mins}m`;
  return `${mins}m`;
}

export function timeAgo(iso: string | null): string {
  if (!iso) return "never";
  const diff = (Date.now() - new Date(iso).getTime()) / 1000;
  if (diff < 5) return "just now";
  if (diff < 60) return `${Math.floor(diff)}s ago`;
  if (diff < 3600) return `${Math.floor(diff / 60)}m ago`;
  return `${Math.floor(diff / 3600)}h ago`;
}

export interface AlertRule {
  enabled: boolean;
  limit: number;
  warn?: number;
  after_secs: number;
}

export type AlertKind = "cpu" | "memory" | "disk" | "offline" | "swap" | "load" | "network_down" | "network_up" | "temperature" | "disk_full";

export interface AlertOverrides extends Partial<Record<AlertKind, AlertRule>> {
  mounts?: Record<string, AlertRule>;
  processes?: Record<string, AlertRule>;
  recipients?: string[];
}

export interface AlertMail {
  enabled: boolean;
  recipients?: string[];
  send_ok: boolean;
  remind_after_secs: number;
}

export interface AlertSettingsData {
  defaults: Record<AlertKind, AlertRule>;
  servers: Record<string, AlertOverrides>;
  mail: AlertMail;
  webhook: { enabled: boolean };
  texts?: Record<string, string>;
  maintenance?: MaintenanceWindow[];
}

export interface MaintenanceWindow {
  server: string | null;
  /** 1 is Monday. */
  days: number[];
  /** Minutes after midnight. */
  start: number;
  minutes: number;
}

export interface Tested {
  channel: "mail" | "webhook";
  error: string | null;
}

export async function testAlerts(): Promise<Tested[]> {
  const res = await fetch(`${API_URL}/api/alerts/test`, { method: "POST", credentials: "include" });
  if (!res.ok) throw new Error(`Couldn't send the test (${res.status}).`);
  return res.json();
}

export interface MessageText {
  key: string;
  label: string;
  default: string;
}

export async function fetchAlerts(): Promise<{
  settings: AlertSettingsData;
  mail_configured: boolean;
  webhook_configured: boolean;
  message_texts: MessageText[];
  timezone: string;
}> {
  const res = await fetch(`${API_URL}/api/alerts`, { cache: "no-store", credentials: "include" });
  if (!res.ok) throw new Error(`Couldn't load the alarm settings (${res.status}).`);
  return res.json();
}

export async function saveAlerts(settings: AlertSettingsData): Promise<void> {
  const res = await fetch(`${API_URL}/api/alerts`, {
    method: "PUT",
    credentials: "include",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(settings),
  });
  if (res.status === 400)
    throw new Error("Not saved: check the ranges, that warnings are below critical, and the addresses.");
  if (!res.ok) throw new Error(`Couldn't save (${res.status}).`);
}

export type TrendRange = "24h" | "7d" | "30d";

/** The peaks of one time bucket; everything is null when the probe sent nothing. */
export interface TrendPoint {
  time: string;
  cpu: number | null;
  mem: number | null;
  disk: number | null;
  rx: number | null;
  tx: number | null;
}

export async function fetchTrend(probeId: string, range: TrendRange): Promise<TrendPoint[]> {
  const res = await fetch(`${API_URL}/api/probes/${probeId}/trend?range=${range}`, {
    cache: "no-store",
    credentials: "include",
  });
  if (!res.ok) throw new Error(`Couldn't load the history (${res.status}).`);
  return res.json();
}

export interface AlarmEvent {
  time: string;
  server: string;
  alarm: string;
  status: "critical" | "warning" | "ok";
  message: string;
}

export interface ActiveAlarm {
  server_id: string;
  alarm: string;
  status: "critical" | "warning" | "ok";
  message: string;
  since: string;
  acked_by: string | null;
}

export async function fetchActiveAlarms(): Promise<ActiveAlarm[]> {
  const res = await fetch(`${API_URL}/api/alerts/active`, { cache: "no-store", credentials: "include" });
  if (!res.ok) throw new Error(`Couldn't load the open alarms (${res.status}).`);
  return res.json();
}

export async function ackAlarm({ server_id, alarm }: ActiveAlarm): Promise<void> {
  const res = await fetch(`${API_URL}/api/alerts/ack`, {
    method: "POST",
    credentials: "include",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ server_id, alarm }),
  });
  if (!res.ok) throw new Error(`Couldn't acknowledge it (${res.status}).`);
}

export const pingUrl = (token: string) => `${API_URL}/api/ping/${token}`;

export async function fetchAlarmHistory(): Promise<AlarmEvent[]> {
  const res = await fetch(`${API_URL}/api/alerts/history`, { cache: "no-store", credentials: "include" });
  if (!res.ok) throw new Error(`Couldn't load the alarm history (${res.status}).`);
  return res.json();
}

async function changeProbe(path: string, method: string, body?: unknown): Promise<void> {
  const res = await fetch(`${API_URL}/api/dashboard/probes/${path}`, {
    method,
    credentials: "include",
    headers: body ? { "Content-Type": "application/json" } : undefined,
    body: body ? JSON.stringify(body) : undefined,
  });
  if (res.status === 400) throw new Error("Use a name of 1 to 64 characters.");
  if (!res.ok) throw new Error(`That didn't work (${res.status}).`);
}

export const renameProbe = (id: string, name: string) => changeProbe(id, "PATCH", { name });
export const removeProbe = (id: string) => changeProbe(id, "DELETE");
export const silenceProbe = (id: string, minutes: number) => changeProbe(`${id}/silence`, "PUT", { minutes });

export interface Check {
  id: string;
  name: string;
  kind: "http" | "tcp" | "job";
  target: string;
  token: string | null;
  result: { ok: boolean; detail: string; cert_days: number | null; at: string } | null;
}

export async function fetchChecks(): Promise<Check[]> {
  const res = await fetch(`${API_URL}/api/checks`, { cache: "no-store", credentials: "include" });
  if (!res.ok) throw new Error(`Couldn't load the checks (${res.status}).`);
  return res.json();
}

export async function addCheck(check: Pick<Check, "name" | "kind" | "target">): Promise<void> {
  const res = await fetch(`${API_URL}/api/checks`, {
    method: "POST",
    credentials: "include",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(check),
  });
  if (res.status === 400) throw new Error("Use a name, and a full http(s) address, host:port or a period like 25h.");
  if (!res.ok) throw new Error(`Couldn't add the check (${res.status}).`);
}

export async function removeCheck(id: string): Promise<void> {
  const res = await fetch(`${API_URL}/api/checks/${id}`, { method: "DELETE", credentials: "include" });
  if (!res.ok) throw new Error(`Couldn't remove it (${res.status}).`);
}
