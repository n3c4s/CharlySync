import { RefreshCw } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useStore } from "../store";
import { Button } from "./ui";
import { relativeTime } from "../lib/format";
import { useEffect, useState } from "react";

function StatusDot({ on, label }: { on: boolean; label: string }) {
  return (
    <span className="flex items-center gap-1.5 text-xs text-slate-500 dark:text-slate-400">
      <span
        className={`h-2 w-2 rounded-full ${
          on
            ? "bg-emerald-500 shadow-[0_0_0_3px_rgb(16_185_129/0.15)]"
            : "bg-slate-300 dark:bg-slate-600"
        }`}
      />
      {label}
    </span>
  );
}

export function Header() {
  const { t } = useTranslation();
  const { device, p2pOnline, s3Online, remotes, syncing, lastSyncAt, syncNow } = useStore();
  const [, force] = useState(0);

  // Re-render periodically so "hace X" stays current.
  useEffect(() => {
    const timer = setInterval(() => force((n) => n + 1), 15000);
    return () => clearInterval(timer);
  }, []);

  const connectedCount = remotes.filter((r) => r.connected).length;

  return (
    <header className="flex h-13 items-center justify-between border-b border-slate-200 bg-white px-5 py-2.5 dark:border-slate-800 dark:bg-slate-900">
      <div className="leading-tight">
        <p className="text-[13px] font-semibold text-slate-900 dark:text-slate-100">
          {device?.name ?? t("header.defaultDevice")}
        </p>
        <p className="text-[11px] text-slate-400 dark:text-slate-500">
          {t("header.lastSync", { time: relativeTime(lastSyncAt) })}
        </p>
      </div>

      <div className="flex items-center gap-4">
        <StatusDot on={p2pOnline} label={t("header.p2p")} />
        <StatusDot
          on={s3Online}
          label={connectedCount > 1 ? `${t("header.s3")} ×${connectedCount}` : t("header.s3")}
        />
        <Button variant="subtle" onClick={() => syncNow()} disabled={syncing}>
          <RefreshCw size={13} className={syncing ? "animate-spin" : ""} />
          {syncing ? t("header.syncing") : t("header.sync")}
        </Button>
      </div>
    </header>
  );
}
