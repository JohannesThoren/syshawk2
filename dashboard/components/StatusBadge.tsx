import { ProbeStatus } from "@/lib/types";

const STATUS: Record<ProbeStatus, { className: string; text: string }> = {
  online: { className: "badge badge-ok", text: "✓ online" },
  offline: { className: "badge badge-danger", text: "✕ offline" },
  pending: { className: "badge badge-warn", text: "… pending" },
};

export function StatusBadge({ status }: { status: ProbeStatus }) {
  return <span className={STATUS[status].className}>{STATUS[status].text}</span>;
}
