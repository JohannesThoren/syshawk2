import { severityColor } from "@/lib/severity";

export function UsageBar({ pct }: { pct: number }) {
  const clamped = Math.max(0, Math.min(100, pct));
  return (
    <div className="h-1.5 w-full overflow-hidden rounded-sm bg-line">
      <div
        className="h-full transition-[width] duration-500 ease-out"
        style={{ width: `${clamped}%`, background: severityColor(clamped) }}
      />
    </div>
  );
}
