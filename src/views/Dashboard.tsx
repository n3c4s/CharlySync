import {
  Folder,
  HardDrive,
  MonitorSmartphone,
  Activity,
  ArrowUpDown,
  CheckCircle2,
  AlertTriangle,
  RefreshCw,
  CloudOff,
} from "lucide-react";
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
    progress,
    remotes,
  } = useStore();
  const totalBytes = folders.reduce((acc, f) => acc + f.stats.total_bytes, 0);
  const totalFiles = folders.reduce((acc, f) => acc + f.stats.file_count, 0);

  // Overall health: syncing > recent errors > offline > safe.
  const recentError = logs.find(
    (l) => l.level === "error" && Date.now() - l.ts < 10 * 60_000,
  );
  const hero = progress
    ? {
        icon: <RefreshCw size={26} className="animate-spin" />,
        tone: "text-indigo-500 bg-indigo-500/10",
        title: t("dashboard.heroSyncing"),
        sub: progress.current_file,
      }
    : recentError
      ? {
          icon: <AlertTriangle size={26} />,
          tone: "text-amber-500 bg-amber-500/10",
          title: t("dashboard.heroAttention"),
          sub: recentError.message,
        }
      : !s3Online && !p2pOnline
        ? {
            icon: <CloudOff size={26} />,
            tone: "text-slate-400 bg-slate-400/10",
            title: t("dashboard.heroOffline"),
            sub: t("dashboard.heroOfflineSub"),
          }
        : {
            icon: <CheckCircle2 size={26} />,
            tone: "text-emerald-500 bg-emerald-500/10",
            title: t("dashboard.heroSafe"),
            sub: t("dashboard.heroSafeSub", {
              folders: folders.length,
              connections: remotes.filter((r) => r.connected).length,
            }),
          };

  return (
    <div className="space-y-4">
      <Card className="flex items-center gap-4 p-5">
        <div className={`grid h-14 w-14 shrink-0 place-items-center rounded-full ${hero.tone}`}>
          {hero.icon}
        </div>
        <div className="min-w-0">
          <p className="text-lg font-semibold tracking-tight text-slate-900 dark:text-slate-100">
            {hero.title}
          </p>
          <p className="truncate text-[13px] text-slate-500 dark:text-slate-400">{hero.sub}</p>
        </div>
      </Card>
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
