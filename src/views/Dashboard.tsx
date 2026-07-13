import {
  CheckCircle2,
  AlertTriangle,
  RefreshCw,
  CloudOff,
  ArrowUp,
  ArrowDown,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { useStore } from "../store";
import { Card } from "../components/ui";
import { MiniBarChart } from "../components/MiniBarChart";
import { formatBytes, relativeTime } from "../lib/format";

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
  const connections = remotes.filter((r) => r.connected).length;

  // Overall health: syncing > recent errors > offline > safe.
  const recentError = logs.find(
    (l) => l.level === "error" && Date.now() - l.ts < 10 * 60_000,
  );
  const hero = progress
    ? {
        icon: <RefreshCw size={30} className="animate-spin" />,
        bg: "from-indigo-600 via-indigo-600 to-violet-600",
        title: t("dashboard.heroSyncing"),
        sub: progress.current_file,
      }
    : recentError
      ? {
          icon: <AlertTriangle size={30} />,
          bg: "from-amber-500 to-orange-600",
          title: t("dashboard.heroAttention"),
          sub: recentError.message,
        }
      : !s3Online && !p2pOnline
        ? {
            icon: <CloudOff size={30} />,
            bg: "from-slate-500 to-slate-600",
            title: t("dashboard.heroOffline"),
            sub: t("dashboard.heroOfflineSub"),
          }
        : {
            icon: <CheckCircle2 size={30} />,
            bg: "from-emerald-500 to-teal-600",
            title: t("dashboard.heroSafe"),
            sub: t("dashboard.heroSafeSub", {
              folders: folders.length,
              connections,
            }),
          };

  const stats: { label: string; value: string }[] = [
    { label: t("dashboard.statFolders"), value: `${folders.length}` },
    {
      label: t("dashboard.statFiles"),
      value: `${totalFiles.toLocaleString()} · ${formatBytes(totalBytes)}`,
    },
    { label: t("dashboard.statDevices"), value: `${peers.length}` },
    {
      label: t("dashboard.statTransports"),
      value: `${p2pOnline ? "P2P" : "—"} · S3 ×${connections}`,
    },
  ];

  return (
    <div className="space-y-4">
      {/* Health banner */}
      <div
        className={`relative overflow-hidden rounded-xl bg-gradient-to-br ${hero.bg} px-6 py-6 text-white shadow-lg`}
      >
        <div className="pointer-events-none absolute -right-8 -top-10 h-44 w-44 rounded-full bg-white/10 blur-2xl" />
        <div className="pointer-events-none absolute -bottom-14 right-24 h-36 w-36 rounded-full bg-black/10 blur-2xl" />
        <div className="relative flex items-center gap-5">
          <div className="grid h-16 w-16 shrink-0 place-items-center rounded-2xl bg-white/15 backdrop-blur">
            {hero.icon}
          </div>
          <div className="min-w-0">
            <p className="text-xl font-semibold tracking-tight">{hero.title}</p>
            <p className="mt-0.5 truncate text-[13px] text-white/75">{hero.sub}</p>
          </div>
          <div className="ml-auto hidden shrink-0 items-center gap-5 text-right sm:flex">
            <div>
              <p className="flex items-center justify-end gap-1 text-sm font-semibold">
                <ArrowUp size={13} /> {formatBytes(sessionUploaded)}
              </p>
              <p className="text-[11px] uppercase tracking-wide text-white/60">
                {t("dashboard.trafficUp")}
              </p>
            </div>
            <div>
              <p className="flex items-center justify-end gap-1 text-sm font-semibold">
                <ArrowDown size={13} /> {formatBytes(sessionDownloaded)}
              </p>
              <p className="text-[11px] uppercase tracking-wide text-white/60">
                {t("dashboard.trafficDown")}
              </p>
            </div>
          </div>
        </div>
      </div>

      {/* Stat strip */}
      <Card className="grid grid-cols-2 divide-slate-100 sm:grid-cols-4 sm:divide-x dark:divide-slate-800">
        {stats.map((s) => (
          <div key={s.label} className="px-4 py-3">
            <p className="text-[11px] font-medium uppercase tracking-wide text-slate-400 dark:text-slate-500">
              {s.label}
            </p>
            <p className="mt-0.5 truncate text-[15px] font-semibold tabular-nums text-slate-900 dark:text-slate-100">
              {s.value}
            </p>
          </div>
        ))}
      </Card>

      <div className="grid grid-cols-1 gap-4 lg:grid-cols-5">
        <Card className="lg:col-span-2">
          <p className="border-b border-slate-100 px-4 py-2.5 text-[13px] font-semibold text-slate-700 dark:border-slate-800 dark:text-slate-200">
            {t("dashboard.activityChart")}
          </p>
          <div className="p-4">
            {syncHistory.length === 0 ? (
              <p className="py-6 text-center text-xs text-slate-400 dark:text-slate-500">
                {t("dashboard.noChartData")}
              </p>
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
          </div>
        </Card>

        <Card className="lg:col-span-3">
          <p className="border-b border-slate-100 px-4 py-2.5 text-[13px] font-semibold text-slate-700 dark:border-slate-800 dark:text-slate-200">
            {t("dashboard.activity")}
          </p>
          {logs.length === 0 ? (
            <p className="px-4 py-8 text-center text-xs text-slate-400 dark:text-slate-500">
              {t("dashboard.noActivity")}
            </p>
          ) : (
            <ul className="max-h-72 divide-y divide-slate-50 overflow-y-auto dark:divide-slate-800/60">
              {logs.slice(0, 20).map((log, i) => (
                <li key={i} className="flex items-center gap-2.5 px-4 py-2 text-[13px]">
                  <span
                    className={`h-1.5 w-1.5 shrink-0 rounded-full ${
                      log.level === "warn"
                        ? "bg-amber-400"
                        : log.level === "error"
                          ? "bg-rose-500"
                          : "bg-emerald-400"
                    }`}
                  />
                  <span className="min-w-0 flex-1 truncate text-slate-600 dark:text-slate-300">
                    {log.message}
                  </span>
                  <span className="shrink-0 text-[11px] tabular-nums text-slate-400 dark:text-slate-600">
                    {relativeTime(log.ts)}
                  </span>
                </li>
              ))}
            </ul>
          )}
        </Card>
      </div>
    </div>
  );
}
