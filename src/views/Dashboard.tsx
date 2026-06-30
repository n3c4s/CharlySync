import { Folder, HardDrive, MonitorSmartphone, Activity } from "lucide-react";
import { useStore } from "../store";
import { Card } from "../components/ui";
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
        <div className="grid h-10 w-10 place-items-center rounded-lg bg-slate-800 text-indigo-300">
          {icon}
        </div>
        <div>
          <p className="text-xs text-slate-400">{label}</p>
          <p className="text-lg font-semibold text-slate-100">{value}</p>
        </div>
      </div>
    </Card>
  );
}

export function Dashboard() {
  const { folders, peers, logs, p2pOnline, s3Online } = useStore();
  const totalBytes = folders.reduce((acc, f) => acc + f.stats.total_bytes, 0);
  const totalFiles = folders.reduce((acc, f) => acc + f.stats.file_count, 0);

  return (
    <div className="space-y-6">
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-4">
        <Stat icon={<Folder size={20} />} label="Carpetas" value={`${folders.length}`} />
        <Stat
          icon={<HardDrive size={20} />}
          label="Archivos / Tamaño"
          value={`${totalFiles} · ${formatBytes(totalBytes)}`}
        />
        <Stat
          icon={<MonitorSmartphone size={20} />}
          label="Dispositivos"
          value={`${peers.length}`}
        />
        <Stat
          icon={<Activity size={20} />}
          label="Transportes"
          value={`${p2pOnline ? "P2P" : "—"} / ${s3Online ? "S3" : "—"}`}
        />
      </div>

      <Card className="p-5">
        <h3 className="mb-3 text-sm font-semibold text-slate-200">
          Actividad reciente
        </h3>
        {logs.length === 0 ? (
          <p className="text-sm text-slate-500">
            Sin actividad todavía. Añade una carpeta y empareja un dispositivo
            para empezar a sincronizar.
          </p>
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
                <span className="flex-1 text-slate-300">{log.message}</span>
                <span className="text-xs text-slate-600">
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
