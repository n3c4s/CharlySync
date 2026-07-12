import {
  Cloud,
  FolderSync,
  LayoutDashboard,
  Folder,
  MonitorSmartphone,
  GitMerge,
  Settings,
  Globe,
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
    { id: "dashboard", label: t("sidebar.nav.dashboard"), icon: <LayoutDashboard size={18} /> },
    { id: "folders", label: t("sidebar.nav.folders"), icon: <Folder size={18} /> },
    { id: "devices", label: t("sidebar.nav.devices"), icon: <MonitorSmartphone size={18} /> },
    { id: "explorer", label: t("sidebar.nav.explorer"), icon: <Cloud size={18} /> },
    { id: "conflicts", label: t("sidebar.nav.conflicts"), icon: <GitMerge size={18} /> },
    { id: "settings", label: t("sidebar.nav.settings"), icon: <Settings size={18} /> },
  ];

  return (
    <aside className="flex w-60 shrink-0 flex-col border-r border-slate-200 bg-slate-50/80 dark:border-slate-800 dark:bg-slate-950/80">
      <div className="flex items-center gap-2.5 px-5 py-5">
        <div className="grid h-9 w-9 place-items-center rounded-lg bg-indigo-500 text-white">
          <FolderSync size={20} />
        </div>
        <div>
          <p className="text-sm font-semibold tracking-tight text-slate-900 dark:text-slate-100">
            Blackpixel Sync
          </p>
          <p className="text-[11px] text-slate-500 dark:text-slate-500">{t("sidebar.tagline")}</p>
        </div>
      </div>

      <nav className="flex-1 space-y-1 px-3">
        {items.map((item) => (
          <button
            key={item.id}
            onClick={() => onChange(item.id)}
            className={`flex w-full items-center gap-3 rounded-lg px-3 py-2 text-sm font-medium transition-colors ${
              view === item.id
                ? "bg-indigo-500/15 text-indigo-600 ring-1 ring-indigo-500/30 dark:text-indigo-200"
                : "text-slate-500 hover:bg-slate-200/60 hover:text-slate-900 dark:text-slate-400 dark:hover:bg-slate-800/60 dark:hover:text-slate-200"
            }`}
          >
            {item.icon}
            {item.label}
          </button>
        ))}
      </nav>

      <div className="space-y-2 border-t border-slate-200 px-3 py-3 dark:border-slate-800">
        <div className="flex items-center gap-1.5 px-2">
          <button
            onClick={() => setLanguage("es")}
            className={`flex-1 rounded-md px-2 py-1 text-xs font-medium transition-colors ${
              language === "es"
                ? "bg-indigo-500/15 text-indigo-600 dark:text-indigo-200"
                : "text-slate-500 hover:bg-slate-200/60 dark:text-slate-400 dark:hover:bg-slate-800/60"
            }`}
          >
            ES
          </button>
          <button
            onClick={() => setLanguage("en")}
            className={`flex-1 rounded-md px-2 py-1 text-xs font-medium transition-colors ${
              language === "en"
                ? "bg-indigo-500/15 text-indigo-600 dark:text-indigo-200"
                : "text-slate-500 hover:bg-slate-200/60 dark:text-slate-400 dark:hover:bg-slate-800/60"
            }`}
          >
            EN
          </button>
          <button
            onClick={toggleTheme}
            title={theme === "dark" ? t("sidebar.themeLight") : t("sidebar.themeDark")}
            className="rounded-md p-1.5 text-slate-500 hover:bg-slate-200/60 hover:text-slate-900 dark:text-slate-400 dark:hover:bg-slate-800/60 dark:hover:text-slate-100"
          >
            {theme === "dark" ? <Sun size={15} /> : <Moon size={15} />}
          </button>
        </div>

        <button
          onClick={() => openUrl(WEBSITE_URL)}
          className="flex w-full items-center gap-2 rounded-lg px-2 py-2 text-xs font-medium text-slate-500 transition-colors hover:bg-slate-200/60 hover:text-indigo-600 dark:text-slate-400 dark:hover:bg-slate-800/60 dark:hover:text-indigo-200"
          title={t("sidebar.websiteTitle")}
        >
          <Globe size={15} />
          {t("sidebar.website")}
        </button>
        <p className="px-2 text-[11px] text-slate-400 dark:text-slate-600">
          {t("sidebar.coreVersion", { version: coreVersion || "…" })}
        </p>
      </div>
    </aside>
  );
}
