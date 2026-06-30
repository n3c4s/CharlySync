import { RefreshCw, Wifi, WifiOff, Cloud, CloudOff } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useStore } from "../store";
import { Badge, Button } from "./ui";
import { relativeTime } from "../lib/format";
import { useEffect, useState } from "react";

export function Header() {
  const { t } = useTranslation();
  const { device, p2pOnline, s3Online, syncing, lastSyncAt, syncNow } = useStore();
  const [, force] = useState(0);

  // Re-render periodically so "hace X" stays current.
  useEffect(() => {
    const timer = setInterval(() => force((n) => n + 1), 15000);
    return () => clearInterval(timer);
  }, []);

  return (
    <header className="flex items-center justify-between border-b border-slate-200 bg-white/60 px-6 py-3.5 dark:border-slate-800 dark:bg-slate-950/60">
      <div>
        <p className="text-sm font-semibold text-slate-900 dark:text-slate-100">
          {device?.name ?? t("header.defaultDevice")}
        </p>
        <p className="text-xs text-slate-500 dark:text-slate-500">
          {t("header.lastSync", { time: relativeTime(lastSyncAt) })}
        </p>
      </div>

      <div className="flex items-center gap-3">
        <Badge tone={p2pOnline ? "green" : "slate"}>
          {p2pOnline ? <Wifi size={13} /> : <WifiOff size={13} />} {t("header.p2p")}
        </Badge>
        <Badge tone={s3Online ? "green" : "slate"}>
          {s3Online ? <Cloud size={13} /> : <CloudOff size={13} />} {t("header.s3")}
        </Badge>
        <Button variant="subtle" onClick={() => syncNow()} disabled={syncing}>
          <RefreshCw size={15} className={syncing ? "animate-spin" : ""} />
          {syncing ? t("header.syncing") : t("header.sync")}
        </Button>
      </div>
    </header>
  );
}
