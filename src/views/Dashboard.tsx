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
import { Card, Caret, WindowCard } from "../components/ui";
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
  // The banner speaks the site's language: a window that crashed, with a fake
  // error code and a shell line underneath.
  const hero = progress
    ? {
        icon: <RefreshCw size={28} className="animate-spin" />,
        code: "RUN 0x5YNC",
        exe: "transfer.exe",
        tone: "spray" as const,
        title: t("dashboard.heroSyncing"),
        sub: progress.current_file,
      }
    : recentError
      ? {
          icon: <AlertTriangle size={28} />,
          code: "ERR 0xDEAD",
          exe: "sync.exe",
          tone: "spray" as const,
          title: t("dashboard.heroAttention"),
          sub: recentError.message,
        }
      : !s3Online && !p2pOnline
        ? {
            icon: <CloudOff size={28} />,
            code: "ERR 0xDARK",
            exe: "uplink.exe",
            tone: "ink" as const,
            title: t("dashboard.heroOffline"),
            sub: t("dashboard.heroOfflineSub"),
          }
        : {
            icon: <CheckCircle2 size={28} />,
            code: "OK 0x200",
            exe: "sneakernet.exe",
            tone: "ink" as const,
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
      <WindowCard
        code={hero.code}
        title={hero.exe}
        tone={hero.tone}
        className="shadow-hard"
      >
        <div className="flex items-center gap-5 px-5 py-5">
          <div className="grid h-14 w-14 shrink-0 place-items-center border-2 border-line text-spray">
            {hero.icon}
          </div>
          <div className="min-w-0">
            <p className="xp-cond text-[30px] text-fg">{hero.title}</p>
            <p className="mt-1.5 truncate font-mono text-[11px] text-fg-mute">
              <span className="text-spray">&gt;</span> {hero.sub}
              <Caret />
            </p>
          </div>
          <div className="ml-auto hidden shrink-0 items-stretch gap-0 text-right sm:flex">
            {[
              { icon: <ArrowUp size={12} />, value: sessionUploaded, label: t("dashboard.trafficUp") },
              { icon: <ArrowDown size={12} />, value: sessionDownloaded, label: t("dashboard.trafficDown") },
            ].map((item) => (
              <div key={item.label} className="border-l-2 border-line-soft px-4">
                <p className="flex items-center justify-end gap-1 font-mono text-[13px] tabular-nums text-fg">
                  {item.icon} {formatBytes(item.value)}
                </p>
                <p className="label-mono mt-1 text-fg-mute">{item.label}</p>
              </div>
            ))}
          </div>
        </div>
      </WindowCard>

      {/* Stat strip */}
      <Card className="grid grid-cols-2 divide-line-soft sm:grid-cols-4 sm:divide-x-2">
        {stats.map((s, i) => (
          <div key={s.label} className="px-4 py-3">
            <p className="label-mono text-fg-mute">
              <span className="text-spray">{String(i + 1).padStart(2, "0")}</span> {s.label}
            </p>
            <p className="mt-1.5 truncate font-mono text-[15px] tabular-nums text-fg">
              {s.value}
            </p>
          </div>
        ))}
      </Card>

      <div className="grid grid-cols-1 gap-4 lg:grid-cols-5">
        <Card className="lg:col-span-2">
          <p className="label-mono border-b-2 border-line px-4 py-2.5 text-fg">
            {t("dashboard.activityChart")}
          </p>
          <div className="p-4">
            {syncHistory.length === 0 ? (
              <p className="py-6 text-center font-mono text-[11px] text-fg-mute">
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
          <p className="label-mono border-b-2 border-line px-4 py-2.5 text-fg">
            {t("dashboard.activity")}
          </p>
          {logs.length === 0 ? (
            <p className="px-4 py-8 text-center font-mono text-[11px] text-fg-mute">
              {t("dashboard.noActivity")}
            </p>
          ) : (
            /* Read as a tail -f, severity stencilled in the gutter. */
            <ul className="max-h-72 divide-y divide-line-soft overflow-y-auto">
              {logs.slice(0, 20).map((log, i) => (
                <li
                  key={i}
                  className="flex items-center gap-2.5 px-4 py-1.5 font-mono text-[11px]"
                >
                  <span
                    className={`shrink-0 tracking-[0.1em] ${
                      log.level === "warn"
                        ? "text-warn"
                        : log.level === "error"
                          ? "text-spray"
                          : "text-term"
                    }`}
                  >
                    {log.level === "warn" ? "[!]" : log.level === "error" ? "[x]" : "[+]"}
                  </span>
                  <span className="min-w-0 flex-1 truncate text-fg-dim">
                    {log.message}
                  </span>
                  <span className="shrink-0 tabular-nums text-fg-mute">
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
