import {
  FolderSync,
  LayoutDashboard,
  Folder,
  MonitorSmartphone,
  GitMerge,
  Settings,
  Globe,
} from "lucide-react";
import type { ReactNode } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";

const WEBSITE_URL = "https://blackpixel.one";

export type View =
  | "dashboard"
  | "folders"
  | "devices"
  | "conflicts"
  | "settings";

const items: { id: View; label: string; icon: ReactNode }[] = [
  { id: "dashboard", label: "Panel", icon: <LayoutDashboard size={18} /> },
  { id: "folders", label: "Carpetas", icon: <Folder size={18} /> },
  { id: "devices", label: "Dispositivos", icon: <MonitorSmartphone size={18} /> },
  { id: "conflicts", label: "Conflictos", icon: <GitMerge size={18} /> },
  { id: "settings", label: "Ajustes", icon: <Settings size={18} /> },
];

export function Sidebar({
  view,
  onChange,
  coreVersion,
}: {
  view: View;
  onChange: (v: View) => void;
  coreVersion: string;
}) {
  return (
    <aside className="flex w-60 shrink-0 flex-col border-r border-slate-800 bg-slate-950/80">
      <div className="flex items-center gap-2.5 px-5 py-5">
        <div className="grid h-9 w-9 place-items-center rounded-lg bg-indigo-500 text-white">
          <FolderSync size={20} />
        </div>
        <div>
          <p className="text-sm font-semibold tracking-tight text-slate-100">
            Blackpixel Sync
          </p>
          <p className="text-[11px] text-slate-500">P2P + S3</p>
        </div>
      </div>

      <nav className="flex-1 space-y-1 px-3">
        {items.map((item) => (
          <button
            key={item.id}
            onClick={() => onChange(item.id)}
            className={`flex w-full items-center gap-3 rounded-lg px-3 py-2 text-sm font-medium transition-colors ${
              view === item.id
                ? "bg-indigo-500/15 text-indigo-200 ring-1 ring-indigo-500/30"
                : "text-slate-400 hover:bg-slate-800/60 hover:text-slate-200"
            }`}
          >
            {item.icon}
            {item.label}
          </button>
        ))}
      </nav>

      <div className="space-y-2 px-3 py-4">
        <button
          onClick={() => openUrl(WEBSITE_URL)}
          className="flex w-full items-center gap-2 rounded-lg px-2 py-2 text-xs font-medium text-slate-400 transition-colors hover:bg-slate-800/60 hover:text-indigo-200"
          title="Abrir blackpixel.one"
        >
          <Globe size={15} />
          blackpixel.one
        </button>
        <p className="px-2 text-[11px] text-slate-600">
          core v{coreVersion || "…"}
        </p>
      </div>
    </aside>
  );
}
