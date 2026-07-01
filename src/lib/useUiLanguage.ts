import { useCallback, useEffect } from "react";
import { useTranslation } from "react-i18next";
import { api } from "./api";
import type { SupportedLanguage } from "../i18n";

/**
 * Wraps i18next's active language and keeps the native tray/menu-bar menu in
 * sync, since that menu is rendered by Rust and can't read i18next directly.
 */
export function useUiLanguage() {
  const { i18n } = useTranslation();
  const language = (i18n.resolvedLanguage ?? "es") as SupportedLanguage;

  useEffect(() => {
    api.setUiLanguage(language).catch(() => {});
  }, [language]);

  const setLanguage = useCallback(
    (lang: SupportedLanguage) => {
      i18n.changeLanguage(lang);
    },
    [i18n],
  );

  return { language, setLanguage };
}
