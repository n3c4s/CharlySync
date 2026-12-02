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
import { Caret } from "./ui";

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
    { id: "dashboard", label: t("sidebar.nav.dashboard"), icon: <LayoutDashboard size={15} /> },
    { id: "folders", label: t("sidebar.nav.folders"), icon: <Folder size={15} /> },
    { id: "explorer", label: t("sidebar.nav.explorer"), icon: <Cloud size={15} /> },
    { id: "devices", label: t("sidebar.nav.devices"), icon: <MonitorSmartphone size={15} /> },
    { id: "conflicts", label: t("sidebar.nav.conflicts"), icon: <GitMerge size={15} /> },
    { id: "machine", label: t("sidebar.nav.machine"), icon: <Laptop size={15} /> },
    { id: "clone", label: t("sidebar.nav.clone"), icon: <HardDrive size={15} /> },
  ];

  const row = (active: boolean) =>
    `group relative flex w-full items-center gap-2.5 border-l-2 py-[7px] pl-3 pr-2 text-left font-mono text-[11px] uppercase tracking-[0.1em] transition-colors ${
      active
        ? "border-spray bg-white/[0.07] text-paper"
        : "border-transparent text-paper-mute hover:border-paper-mute hover:bg-white/[0.04] hover:text-paper"
    }`;

  return (
    <aside className="flex w-56 shrink-0 flex-col bg-ink text-paper">
      <div className="flex items-center gap-2.5 px-4 pb-4 pt-5">
        <span className="text-paper">
          <Logo size={32} />
        </span>
        <div className="leading-none">
          <p className="xp-cond text-[19px] text-paper">
            SNEAKERNET<span className="text-spray">_</span>
          </p>
          <p className="label-mono mt-1 text-paper-mute">by unsupported</p>
        </div>
      </div>

      {/* The one handwritten thing in a UI otherwise made of stencils. */}
      <p className="mb-3 -rotate-2 whitespace-pre-line px-4 font-marker text-[13px] leading-tight text-spray/90">
        {t("sidebar.scrawl")}
      </p>

      <div className="mx-4 mb-3 border-t-2 border-dashed border-paper-mute/40" />

      <nav className="flex-1 space-y-px px-1.5">
        {items.map((item, i) => (
          <button key={item.id} onClick={() => onChange(item.id)} className={row(view === item.id)}>
            <span className="w-4 shrink-0 text-[9px] tabular-nums text-spray/70">
              {String(i + 1).padStart(2, "0")}
            </span>
            <span className={view === item.id ? "text-spray" : ""}>{item.icon}</span>
            <span className="truncate">{item.label}</span>
          </button>
        ))}
      </nav>

      <div className="px-1.5 pb-2">
        <button onClick={() => onChange("settings")} className={row(view === "settings")}>
          <span className="w-4 shrink-0 text-[9px] tabular-nums text-spray/70">//</span>
          <span className={view === "settings" ? "text-spray" : ""}>
            <Settings size={15} />
          </span>
          <span className="truncate">{t("sidebar.nav.settings")}</span>
        </button>
      </div>

      <div className="border-t-2 border-paper/15 px-3 py-3">
        <div className="flex items-center justify-between">
          <div className="flex items-center">
            {(["es", "en"] as const).map((code) => (
              <button
                key={code}
                onClick={() => setLanguage(code)}
                className={`border-2 px-1.5 py-0.5 font-mono text-[10px] uppercase tracking-[0.14em] transition-colors ${
                  language === code
                    ? "border-spray bg-spray text-white"
                    : "border-transparent text-paper-mute hover:text-paper"
                }`}
              >
                {code}
              </button>
            ))}
          </div>
          <button
            onClick={toggleTheme}
            title={theme === "dark" ? t("sidebar.themeLight") : t("sidebar.themeDark")}
            className="border-2 border-transparent p-1 text-paper-mute hover:border-paper-mute hover:text-paper"
          >
            {theme === "dark" ? <Sun size={13} /> : <Moon size={13} />}
          </button>
        </div>
        <button
          onClick={() => openUrl(WEBSITE_URL)}
          className="mt-2 block text-left font-mono text-[9px] uppercase tracking-[0.14em] text-paper-mute transition-colors hover:text-spray"
          title={t("sidebar.websiteTitle")}
        >
          unsupported.one
          <br />
          {t("sidebar.coreVersion", { version: coreVersion || "…" })}
          <Caret />
        </button>
      </div>
    </aside>
  );
}
