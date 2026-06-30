import type { SyncHistoryEntry } from "../store";

export function MiniBarChart({
  data,
  formatTooltip,
}: {
  data: SyncHistoryEntry[];
  formatTooltip: (entry: SyncHistoryEntry) => string;
}) {
  const max = Math.max(1, ...data.map((d) => d.downloaded + d.deleted));

  return (
    <div className="flex h-24 items-end gap-1">
      {data.map((entry, i) => {
        const total = entry.downloaded + entry.deleted;
        const heightPct = Math.max(6, (total / max) * 100);
        return (
          <div key={i} className="group relative flex-1" title={formatTooltip(entry)}>
            <div
              className={`w-full rounded-t-sm transition-all ${
                entry.conflicts > 0
                  ? "bg-amber-400 dark:bg-amber-500"
                  : "bg-indigo-400 dark:bg-indigo-500"
              }`}
              style={{ height: `${heightPct}%` }}
            />
          </div>
        );
      })}
    </div>
  );
}
