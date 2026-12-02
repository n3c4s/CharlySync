import {
  Cloud,
  HardDrive,
  LayoutDashboard,
  Laptop,
  Folder,
  MonitorSmartphone,
  GitMerge,
  Settings,
  Sun,
  Moon,
} from "lucide-react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useThemeStore } from "../lib/theme";
import { useUiLanguage } from "../lib/useUiLanguage";

const WEBSITE_URL = "https://blackpixel.one";

export type View =
  | "dashboard"
  | "folders"
  | "devices"
  | "explorer"
  | "conflicts"
  | "machine"
  | "clone"
  | "settings";

export function Sidebar({
  view,
  onChange,
  coreVersion,
}: {
  view: View;
  onChange: (v: View) => void;
  coreVersion: string;
}) {
  const { t } = useTranslation();
  const { theme, toggleTheme } = useThemeStore();
  const { language, setLanguage } = useUiLanguage();

  const items: { id: View; label: string; icon: ReactNode }[] = [
    { id: "dashboard", label: t("sidebar.nav.dashboard"), icon: <LayoutDashboard size={16} /> },
    { id: "folders", label: t("sidebar.nav.folders"), icon: <Folder size={16} /> },
    { id: "explorer", label: t("sidebar.nav.explorer"), icon: <Cloud size={16} /> },
    { id: "devices", label: t("sidebar.nav.devices"), icon: <MonitorSmartphone size={16} /> },
    { id: "conflicts", label: t("sidebar.nav.conflicts"), icon: <GitMerge size={16} /> },
    { id: "machine", label: t("sidebar.nav.machine"), icon: <Laptop size={16} /> },
    { id: "clone", label: t("sidebar.nav.clone"), icon: <HardDrive size={16} /> },
  ];

  const itemClass = (active: boolean) =>
    `flex w-full items-center gap-2.5 rounded-md px-2.5 py-[7px] text-[13px] transition-colors ${
      active
        ? "bg-white/10 font-medium text-white"
        : "text-zinc-400 hover:bg-white/5 hover:text-zinc-100"
    }`;

  return (
    <aside className="flex w-52 shrink-0 flex-col border-r border-black/40 bg-zinc-950 text-zinc-100">
      <div className="flex items-center gap-2.5 px-4 pb-4 pt-5">
        {/* The black pixel. */}
        <div className="grid h-8 w-8 place-items-center rounded-[7px] bg-gradient-to-br from-zinc-700 to-zinc-900 ring-1 ring-white/15">
          <div className="h-2.5 w-2.5 rounded-[3px] bg-indigo-400" />
        </div>
        <div className="leading-tight">
          <p className="text-[13px] font-semibold tracking-tight text-white">Blackpixel</p>
          <p className="text-[11px] font-medium tracking-wide text-zinc-500">SYNC</p>
        </div>
      </div>

      <nav className="flex-1 space-y-0.5 px-2.5">
        {items.map((item) => (
          <button key={item.id} onClick={() => onChange(item.id)} className={itemClass(view === item.id)}>
            <span className={view === item.id ? "text-indigo-400" : ""}>{item.icon}</span>
            {item.label}
          </button>
        ))}
      </nav>

      <div className="space-y-0.5 px-2.5 pb-2">
        <button onClick={() => onChange("settings")} className={itemClass(view === "settings")}>
          <span className={view === "settings" ? "text-indigo-400" : ""}>
            <Settings size={16} />
          </span>
          {t("sidebar.nav.settings")}
        </button>
      </div>

      <div className="border-t border-white/10 px-4 py-3">
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-0.5 text-[11px] font-medium">
            <button
              onClick={() => setLanguage("es")}
              className={`rounded px-1.5 py-0.5 ${
                language === "es" ? "bg-white/10 text-white" : "text-zinc-500 hover:text-zinc-300"
              }`}
            >
              ES
            </button>
            <button
              onClick={() => setLanguage("en")}
              className={`rounded px-1.5 py-0.5 ${
                language === "en" ? "bg-white/10 text-white" : "text-zinc-500 hover:text-zinc-300"
              }`}
            >
              EN
            </button>
          </div>
          <button
            onClick={toggleTheme}
            title={theme === "dark" ? t("sidebar.themeLight") : t("sidebar.themeDark")}
            className="rounded p-1 text-zinc-500 hover:bg-white/5 hover:text-zinc-200"
          >
            {theme === "dark" ? <Sun size={14} /> : <Moon size={14} />}
          </button>
        </div>
        <button
          onClick={() => openUrl(WEBSITE_URL)}
          className="mt-1.5 block text-[11px] text-zinc-600 transition-colors hover:text-indigo-400"
          title={t("sidebar.websiteTitle")}
        >
          blackpixel.one · {t("sidebar.coreVersion", { version: coreVersion || "…" })}
        </button>
      </div>
    </aside>
  );
}
