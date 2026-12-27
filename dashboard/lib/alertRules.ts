import { AlertKind, AlertOverrides, AlertRule, AlertSettingsData } from "./api";

/** A row in the editor: a built-in kind, one disk, or one watched process. */
export type Target = { kind: AlertKind } | { mount: string } | { process: string };

function ownRule(s: AlertSettingsData, server: string, t: Target): AlertRule | undefined {
  const o = s.servers[server];
  if ("mount" in t) return o?.mounts?.[t.mount];
  if ("process" in t) return o?.processes?.[t.process];
  return o?.[t.kind];
}

export function isOwn(s: AlertSettingsData, server: string, t: Target): boolean {
  return ownRule(s, server, t) !== undefined;
}

/** The rule in force: the disk's own, else the server's, else the default. */
export function ruleFor(s: AlertSettingsData, server: string | null, t: Target): AlertRule {
  const own = server ? ownRule(s, server, t) : undefined;
  if (own) return own;
  if ("mount" in t) return ruleFor(s, server, { kind: "disk" });
  if ("process" in t) return { enabled: true, limit: 0, after_secs: 60 };
  return s.defaults[t.kind];
}

export function setRule(
  s: AlertSettingsData,
  server: string | null,
  t: Target,
  rule: AlertRule
): AlertSettingsData {
  if (!server) {
    return "kind" in t ? { ...s, defaults: { ...s.defaults, [t.kind]: rule } } : s;
  }
  const o: AlertOverrides = s.servers[server] ?? {};
  const next =
    "mount" in t
      ? { ...o, mounts: { ...o.mounts, [t.mount]: rule } }
      : "process" in t
        ? { ...o, processes: { ...o.processes, [t.process]: rule } }
        : { ...o, [t.kind]: rule };
  return { ...s, servers: { ...s.servers, [server]: next } };
}

/** Forgets a server that no longer differs from the default. */
function withServer(s: AlertSettingsData, server: string, o: AlertOverrides): AlertSettingsData {
  const servers = { ...s.servers, [server]: o };
  const empty = Object.values(o).every((v) => v === undefined || Object.keys(v).length === 0);
  if (empty) delete servers[server];
  return { ...s, servers };
}

/** Drops a server's own rule, so it follows the level above again. */
export function inherit(s: AlertSettingsData, server: string, t: Target): AlertSettingsData {
  const o: AlertOverrides = { ...s.servers[server] };
  if ("mount" in t) {
    const mounts = { ...o.mounts };
    delete mounts[t.mount];
    o.mounts = mounts;
  } else if ("process" in t) {
    const processes = { ...o.processes };
    delete processes[t.process];
    o.processes = processes;
  } else {
    delete o[t.kind];
  }
  return withServer(s, server, o);
}

export function setRecipients(
  s: AlertSettingsData,
  server: string | null,
  recipients: string[]
): AlertSettingsData {
  if (!server) return { ...s, mail: { ...s.mail, recipients } };
  return withServer(s, server, { ...s.servers[server], recipients });
}
