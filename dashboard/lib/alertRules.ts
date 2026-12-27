import { AlertKind, AlertOverrides, AlertRule, AlertSettingsData } from "./api";

/** A row in the editor: one of the four kinds, or one disk by mount point. */
export type Target = { kind: AlertKind } | { mount: string };

function ownRule(s: AlertSettingsData, server: string, t: Target): AlertRule | undefined {
  const o = s.servers[server];
  return "mount" in t ? o?.mounts?.[t.mount] : o?.[t.kind];
}

export function isOwn(s: AlertSettingsData, server: string, t: Target): boolean {
  return ownRule(s, server, t) !== undefined;
}

/** The rule in force: the disk's own, else the server's, else the default. */
export function ruleFor(s: AlertSettingsData, server: string | null, t: Target): AlertRule {
  const own = server ? ownRule(s, server, t) : undefined;
  if (own) return own;
  return "mount" in t ? ruleFor(s, server, { kind: "disk" }) : s.defaults[t.kind];
}

export function setRule(
  s: AlertSettingsData,
  server: string | null,
  t: Target,
  rule: AlertRule
): AlertSettingsData {
  if (!server) {
    return "mount" in t ? s : { ...s, defaults: { ...s.defaults, [t.kind]: rule } };
  }
  const o: AlertOverrides = s.servers[server] ?? {};
  const next =
    "mount" in t ? { ...o, mounts: { ...o.mounts, [t.mount]: rule } } : { ...o, [t.kind]: rule };
  return { ...s, servers: { ...s.servers, [server]: next } };
}

/** Drops a server's own rule, so it follows the level above again. */
export function inherit(s: AlertSettingsData, server: string, t: Target): AlertSettingsData {
  const o: AlertOverrides = { ...s.servers[server] };
  if ("mount" in t) {
    const mounts = { ...o.mounts };
    delete mounts[t.mount];
    o.mounts = mounts;
  } else {
    delete o[t.kind];
  }
  const servers = { ...s.servers, [server]: o };
  const empty = Object.keys(o).every((k) => k === "mounts" && !Object.keys(o.mounts ?? {}).length);
  if (empty) delete servers[server];
  return { ...s, servers };
}
