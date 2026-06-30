import { RefreshCw, Wifi, WifiOff, Cloud, CloudOff } from "lucide-react";
import { useStore } from "../store";
import { Badge, Button } from "./ui";
import { relativeTime } from "../lib/format";
import { useEffect, useState } from "react";

export function Header() {
  const { device, p2pOnline, s3Online, syncing, lastSyncAt, syncNow } = useStore();
  const [, force] = useState(0);

  // Re-render periodically so "hace X" stays current.
  useEffect(() => {
    const t = setInterval(() => force((n) => n + 1), 15000);
    return () => clearInterval(t);
  }, []);

  return (
    <header className="flex items-center justify-between border-b border-slate-800 bg-slate-950/60 px-6 py-3.5">
      <div>
        <p className="text-sm font-semibold text-slate-100">
          {device?.name ?? "Dispositivo"}
        </p>
        <p className="text-xs text-slate-500">
          Última sincronización: {relativeTime(lastSyncAt)}
        </p>
      </div>

      <div className="flex items-center gap-3">
        <Badge tone={p2pOnline ? "green" : "slate"}>
          {p2pOnline ? <Wifi size={13} /> : <WifiOff size={13} />} P2P
        </Badge>
        <Badge tone={s3Online ? "green" : "slate"}>
          {s3Online ? <Cloud size={13} /> : <CloudOff size={13} />} S3
        </Badge>
        <Button variant="subtle" onClick={() => syncNow()} disabled={syncing}>
          <RefreshCw size={15} className={syncing ? "animate-spin" : ""} />
          {syncing ? "Sincronizando…" : "Sincronizar"}
        </Button>
      </div>
    </header>
  );
}
