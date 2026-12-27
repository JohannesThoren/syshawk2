import { ProcessInfo } from "@/lib/types";
import { formatBytes } from "@/lib/api";

export function ProcessTable({ processes }: { processes: ProcessInfo[] }) {
  return (
    <div className="card overflow-x-auto !p-0">
      <table className="table">
        <thead>
          <tr>
            <th>process</th>
            <th className="w-20">pid</th>
            <th className="w-20 !text-right">cpu</th>
            <th className="w-28 !text-right">memory</th>
          </tr>
        </thead>
        <tbody className="tabular font-mono">
          {processes.map((p) => (
            <tr key={p.pid}>
              <td className="max-w-0 truncate">{p.name}</td>
              <td className="text-muted">{p.pid}</td>
              <td className="text-right">{p.cpu_usage_pct.toFixed(1)}%</td>
              <td className="text-right text-muted">{formatBytes(p.memory_bytes)}</td>
            </tr>
          ))}
          {processes.length === 0 && (
            <tr>
              <td colSpan={4} className="text-center text-muted">No process data yet.</td>
            </tr>
          )}
        </tbody>
      </table>
    </div>
  );
}
