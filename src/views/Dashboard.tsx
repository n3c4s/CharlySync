import { Folder, HardDrive, MonitorSmartphone, Activity, ArrowUpDown } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useStore } from "../store";
import { Card } from "../components/ui";
import { MiniBarChart } from "../components/MiniBarChart";
import { formatBytes, relativeTime } from "../lib/format";
import type { ReactNode } from "react";

function Stat({
  icon,
  label,
  value,
}: {
  icon: ReactNode;
  label: string;
  value: string;
}) {
  return (
    <Card className="p-4">
      <div className="flex items-center gap-3">
        <div className="grid h-10 w-10 place-items-center rounded-lg bg-slate-100 text-indigo-500 dark:bg-slate-800 dark:text-indigo-300">
          {icon}
        </div>
        <div>
          <p className="text-xs text-slate-500 dark:text-slate-400">{label}</p>
          <p className="text-lg font-semibold text-slate-900 dark:text-slate-100">{value}</p>
        </div>
      </div>
    </Card>
  );
}

export function Dashboard() {
  const { t } = useTranslation();
  const {
    folders,
    peers,
    logs,
    p2pOnline,
    s3Online,
    syncHistory,
    sessionUploaded,
    sessionDownloaded,
  } = useStore();
  const totalBytes = folders.reduce((acc, f) => acc + f.stats.total_bytes, 0);
  const totalFiles = folders.reduce((acc, f) => acc + f.stats.file_count, 0);

  return (
    <div className="space-y-6">
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-4">
        <Stat icon={<Folder size={20} />} label={t("dashboard.statFolders")} value={`${folders.length}`} />
        <Stat
          icon={<HardDrive size={20} />}
          label={t("dashboard.statFiles")}
          value={`${totalFiles} · ${formatBytes(totalBytes)}`}
        />
        <Stat
          icon={<MonitorSmartphone size={20} />}
          label={t("dashboard.statDevices")}
          value={`${peers.length}`}
        />
        <Stat
          icon={<Activity size={20} />}
          label={t("dashboard.statTransports")}
          value={`${p2pOnline ? "P2P" : "—"} / ${s3Online ? "S3" : "—"}`}
        />
        <div className="sm:col-span-2 lg:col-span-4">
          <Card className="flex items-center gap-3 p-4">
            <div className="grid h-10 w-10 place-items-center rounded-lg bg-slate-100 text-indigo-500 dark:bg-slate-800 dark:text-indigo-300">
              <ArrowUpDown size={20} />
            </div>
            <div>
              <p className="text-xs text-slate-500 dark:text-slate-400">
                {t("dashboard.statTraffic")}
              </p>
              <p className="text-lg font-semibold text-slate-900 dark:text-slate-100">
                ↑ {formatBytes(sessionUploaded)}{" "}
                <span className="mx-1 text-slate-300 dark:text-slate-700">·</span> ↓{" "}
                {formatBytes(sessionDownloaded)}
              </p>
            </div>
          </Card>
        </div>
      </div>

      <Card className="p-5">
        <h3 className="mb-3 text-sm font-semibold text-slate-700 dark:text-slate-200">
          {t("dashboard.activityChart")}
        </h3>
        {syncHistory.length === 0 ? (
          <p className="text-sm text-slate-500 dark:text-slate-500">{t("dashboard.noChartData")}</p>
        ) : (
          <MiniBarChart
            data={syncHistory}
            formatTooltip={(entry) =>
              entry.conflicts > 0
                ? t("dashboard.chartTooltipWithConflicts", {
                    total: entry.downloaded + entry.deleted,
                    conflicts: entry.conflicts,
                  })
                : t("dashboard.chartTooltip", { total: entry.downloaded + entry.deleted })
            }
          />
        )}
      </Card>

      <Card className="p-5">
        <h3 className="mb-3 text-sm font-semibold text-slate-700 dark:text-slate-200">
          {t("dashboard.activity")}
        </h3>
        {logs.length === 0 ? (
          <p className="text-sm text-slate-500 dark:text-slate-500">{t("dashboard.noActivity")}</p>
        ) : (
          <ul className="space-y-2">
            {logs.slice(0, 12).map((log, i) => (
              <li key={i} className="flex items-center gap-3 text-sm">
                <span
                  className={`h-1.5 w-1.5 rounded-full ${
                    log.level === "warn"
                      ? "bg-amber-400"
                      : log.level === "error"
                        ? "bg-rose-400"
                        : "bg-emerald-400"
                  }`}
                />
                <span className="flex-1 text-slate-700 dark:text-slate-300">{log.message}</span>
                <span className="text-xs text-slate-400 dark:text-slate-600">
                  {relativeTime(log.ts)}
                </span>
              </li>
            ))}
          </ul>
        )}
      </Card>
    </div>
  );
}
