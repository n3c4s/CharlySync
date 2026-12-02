import { RefreshCw } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useStore } from "../store";
import { Button } from "./ui";
import { relativeTime } from "../lib/format";
import { useEffect, useState } from "react";

/** A link state, stencilled like a patch bay label: `[ P2P · OK ]`. */
function StatusDot({ on, label }: { on: boolean; label: string }) {
  return (
    <span
      className={`flex items-center gap-1.5 border-2 px-1.5 py-0.5 font-mono text-[10px] uppercase tracking-[0.14em] ${
        on ? "border-term/60 text-term" : "border-line-soft text-fg-mute"
      }`}
    >
      <span className={`h-1.5 w-1.5 ${on ? "bg-term" : "bg-fg-mute"}`} />
      {label}
      <span className="opacity-60">{on ? "ok" : "off"}</span>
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
    <header className="flex h-14 items-center justify-between gap-4 border-b-2 border-line bg-surface px-5">
      <div className="min-w-0 leading-none">
        <p className="xp-cond truncate text-[17px] text-fg">
          {device?.name ?? t("header.defaultDevice")}
        </p>
        <p className="mt-1 truncate font-mono text-[10px] uppercase tracking-[0.14em] text-fg-mute">
          <span className="text-spray">&gt;</span>{" "}
          {t("header.lastSync", { time: relativeTime(lastSyncAt) })}
        </p>
      </div>

      <div className="flex shrink-0 items-center gap-2">
        <StatusDot on={p2pOnline} label={t("header.p2p")} />
        <StatusDot
          on={s3Online}
          label={connectedCount > 1 ? `${t("header.s3")} ×${connectedCount}` : t("header.s3")}
        />
        <Button variant="primary" onClick={() => syncNow()} disabled={syncing}>
          <RefreshCw size={12} className={syncing ? "animate-spin" : ""} />
          {syncing ? t("header.syncing") : t("header.sync")}
        </Button>
      </div>
    </header>
  );
}
