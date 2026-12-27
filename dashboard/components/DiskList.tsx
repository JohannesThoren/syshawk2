import { DiskInfo } from "@/lib/types";
import { formatBytes } from "@/lib/api";
import { UsageBar } from "./UsageBar";

export function DiskList({ disks }: { disks: DiskInfo[] }) {
  return (
    <div className="card divide-y divide-line !p-0">
      {disks.map((d) => {
        const used = d.total_bytes - d.available_bytes;
        const pct = d.total_bytes > 0 ? (used / d.total_bytes) * 100 : 0;
        return (
          <div key={d.mount_point} className="flex flex-wrap items-center gap-x-4 gap-y-1 px-4 py-2.5">
            <div className="w-40 truncate font-mono text-sm">{d.mount_point}</div>
            <div className="min-w-24 flex-1">
              <UsageBar pct={pct} />
            </div>
            <div className="tabular text-right font-mono text-xs text-muted">
              {pct.toFixed(0)}% · {formatBytes(used)} / {formatBytes(d.total_bytes)}
            </div>
          </div>
        );
      })}
    </div>
  );
}
