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
import { Logo } from "./Logo";

const WEBSITE_URL = "https://unsupported.one";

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
        ? "bg-white/10 font-medium text-paper"
        : "text-paper-mute hover:bg-white/5 hover:text-paper"
    }`;

  return (
    <aside className="flex w-52 shrink-0 flex-col border-r border-black/40 bg-ink text-paper">
      <div className="flex items-center gap-2.5 px-4 pb-4 pt-5">
        <span className="text-paper">
          <Logo size={30} />
        </span>
        <div className="leading-tight">
          <p className="font-display text-[14px] font-extrabold tracking-tight text-paper">
            SNEAKERNET<span className="text-spray">_</span>
          </p>
          <p className="font-mono text-[10px] uppercase tracking-wider text-paper-mute">
            by unsupported
          </p>
        </div>
      </div>

      <nav className="flex-1 space-y-0.5 px-2.5">
        {items.map((item) => (
          <button key={item.id} onClick={() => onChange(item.id)} className={itemClass(view === item.id)}>
            <span className={view === item.id ? "text-spray" : ""}>{item.icon}</span>
            {item.label}
          </button>
        ))}
      </nav>

      <div className="space-y-0.5 px-2.5 pb-2">
        <button onClick={() => onChange("settings")} className={itemClass(view === "settings")}>
          <span className={view === "settings" ? "text-spray" : ""}>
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
                language === "es" ? "bg-white/10 text-paper" : "text-paper-mute hover:text-paper-dim"
              }`}
            >
              ES
            </button>
            <button
              onClick={() => setLanguage("en")}
              className={`rounded px-1.5 py-0.5 ${
                language === "en" ? "bg-white/10 text-paper" : "text-paper-mute hover:text-paper-dim"
              }`}
            >
              EN
            </button>
          </div>
          <button
            onClick={toggleTheme}
            title={theme === "dark" ? t("sidebar.themeLight") : t("sidebar.themeDark")}
            className="rounded p-1 text-paper-mute hover:bg-white/5 hover:text-paper-dim"
          >
            {theme === "dark" ? <Sun size={14} /> : <Moon size={14} />}
          </button>
        </div>
        <button
          onClick={() => openUrl(WEBSITE_URL)}
          className="mt-1.5 block font-mono text-[10px] text-paper-mute transition-colors hover:text-spray"
          title={t("sidebar.websiteTitle")}
        >
          unsupported.one · {t("sidebar.coreVersion", { version: coreVersion || "…" })}
        </button>
      </div>
    </aside>
  );
}
