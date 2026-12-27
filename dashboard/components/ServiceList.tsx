import { Snapshot } from "@/lib/types";

/** What is down, by name; what is up, as a count. */
export function ServiceList({ services }: { services: NonNullable<Snapshot["services"]> }) {
  // The bare "service:" and "docker:" entries only say the kind was listed.
  const real = services.filter((s) => !s.name.endsWith(":"));
  const down = real.filter((s) => !s.up);
  return (
    <section className="space-y-3">
      <h2 className="section-title">services and containers</h2>
      <p className="font-mono text-sm text-muted">
        {real.length - down.length} running, {down.length} down
      </p>
      {down.length > 0 && (
        <ul className="flex flex-wrap gap-2">
          {down.map((s) => (
            <li key={s.name} className="badge badge-danger">✕ {s.name} ({s.state})</li>
          ))}
        </ul>
      )}
    </section>
  );
}
