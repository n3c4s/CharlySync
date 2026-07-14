import { useEffect, useState } from "react";
import {
  Download,
  Laptop,
  LogOut,
  Package,
  RefreshCw,
  Save,
  ScanSearch,
  Trash2,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { useStore } from "../store";
import { api } from "../lib/api";
import { Button, Card, Input, SectionTitle, SearchInput } from "../components/ui";
import { toast } from "../lib/toast";
import { confirmAction } from "../lib/confirm";
import type { AppStatus, WorkspaceApp } from "../lib/types";

const PROFILES = [
  { id: "permanent", key: "machine.profilePermanent", hintKey: "machine.profilePermanentHint" },
  { id: "temporary", key: "machine.profileTemporary", hintKey: "machine.profileTemporaryHint" },
  { id: "show", key: "machine.profileShow", hintKey: "machine.profileShowHint" },
];

export function Machine() {
  const { t } = useTranslation();
  const { device, refreshDevice } = useStore();

  // ---- Device name -----------------------------------------------------------
  const [name, setName] = useState("");
  const [savingName, setSavingName] = useState(false);
  useEffect(() => {
    if (device) setName(device.name);
  }, [device]);

  const saveName = async () => {
    setSavingName(true);
    try {
      await api.setDeviceName(name);
      await refreshDevice();
      toast.success(t("settings.deviceNameSuccess"));
    } catch (e) {
      toast.error(String(e));
    } finally {
      setSavingName(false);
    }
  };

  // ---- Profile ---------------------------------------------------------------
  const [profile, setProfile] = useState("permanent");
  useEffect(() => {
    api.getMachineProfile().then(setProfile).catch(() => {});
  }, []);

  const changeProfile = async (p: string) => {
    setProfile(p);
    try {
      await api.setMachineProfile(p);
    } catch (e) {
      toast.error(String(e));
    }
  };

  // ---- Workspace apps + detection --------------------------------------------
  const [apps, setApps] = useState<AppStatus[] | null>(null);
  const [appBusy, setAppBusy] = useState<string | null>(null);
  const [detected, setDetected] = useState<WorkspaceApp[] | null>(null);
  const [detecting, setDetecting] = useState(false);
  const [detectQuery, setDetectQuery] = useState("");

  const refreshApps = async () => {
    try {
      setApps(await api.listApps());
    } catch (e) {
      toast.error(String(e));
    }
  };
  useEffect(() => {
    refreshApps();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const detect = async () => {
    setDetecting(true);
    try {
      const found = await api.detectInstalledApps();
      const known = new Set((apps ?? []).map((a) => a.winget_id || a.brew_id));
      setDetected(found.filter((f) => !known.has(f.winget_id || f.brew_id)));
    } catch (e) {
      toast.error(String(e));
    } finally {
      setDetecting(false);
    }
  };

  const addDetected = async (app: WorkspaceApp) => {
    const list = (apps ?? []).map(({ installed: _i, ...a }) => a);
    list.push(app);
    try {
      await api.setWorkspaceApps(list);
      setDetected((d) => (d ?? []).filter((x) => x.winget_id !== app.winget_id));
      await refreshApps();
      toast.success(t("machine.appAdded", { name: app.name }));
    } catch (e) {
      toast.error(String(e));
    }
  };

  const removeApp = async (nameToRemove: string) => {
    const list = (apps ?? [])
      .filter((a) => a.name !== nameToRemove)
      .map(({ installed: _i, ...a }) => a);
    try {
      await api.setWorkspaceApps(list);
      await refreshApps();
    } catch (e) {
      toast.error(String(e));
    }
  };

  const installOne = async (appName: string) => {
    setAppBusy(appName);
    try {
      await api.installApp(appName);
      toast.success(t("settings.appInstalled", { name: appName }));
      await refreshApps();
    } catch (e) {
      toast.error(String(e));
    } finally {
      setAppBusy(null);
    }
  };

  const missing = (apps ?? []).filter((a) => a.installed === false);

  // ---- Leave -----------------------------------------------------------------
  const leaveComputer = async () => {
    const first = await confirmAction({
      title: t("settings.leaveTitle"),
      message: t("settings.leaveMessage"),
      danger: true,
      confirmLabel: t("settings.leaveConfirm1"),
    });
    if (!first) return;
    const second = await confirmAction({
      title: t("settings.leaveTitle2"),
      message: t("settings.leaveMessage2"),
      danger: true,
      confirmLabel: t("settings.leaveConfirm2"),
    });
    if (!second) return;
    try {
      toast.success(t("settings.leaving"));
      await api.leaveComputer(true);
    } catch (e) {
      toast.error(String(e));
    }
  };

  const filteredDetected = (detected ?? []).filter((d) =>
    d.name.toLowerCase().includes(detectQuery.toLowerCase()),
  );

  return (
    <div className="space-y-4">
      <SectionTitle title={t("machine.title")} subtitle={t("machine.subtitle")} />

      {/* Identity + profile */}
      <Card className="space-y-4 p-4">
        <div className="flex items-end gap-2">
          <div className="flex-1">
            <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
              {t("settings.deviceNameLabel")}
            </label>
            <Input value={name} onChange={(e) => setName(e.target.value)} />
          </div>
          <Button onClick={saveName} disabled={savingName || !name.trim()}>
            <Save size={14} /> {t("common.save")}
          </Button>
        </div>

        <div>
          <p className="mb-2 text-xs text-slate-500 dark:text-slate-400">
            {t("settings.machineProfile")}
          </p>
          <div className="grid grid-cols-1 gap-2 sm:grid-cols-3">
            {PROFILES.map((p) => (
              <button
                key={p.id}
                onClick={() => changeProfile(p.id)}
                className={`rounded-lg border px-3 py-2.5 text-left transition-colors ${
                  profile === p.id
                    ? "border-indigo-400 bg-indigo-50 dark:border-indigo-500/60 dark:bg-indigo-500/10"
                    : "border-slate-200 hover:border-slate-300 dark:border-slate-700 dark:hover:border-slate-600"
                }`}
              >
                <p className="flex items-center gap-1.5 text-[13px] font-medium text-slate-900 dark:text-slate-100">
                  <Laptop size={14} className={profile === p.id ? "text-indigo-500" : "text-slate-400"} />
                  {t(p.key)}
                </p>
                <p className="mt-0.5 text-[11px] leading-4 text-slate-500 dark:text-slate-400">
                  {t(p.hintKey)}
                </p>
              </button>
            ))}
          </div>
        </div>
      </Card>

      {/* Workspace apps */}
      <div>
        <SectionTitle
          title={t("settings.appsTitle")}
          subtitle={t("machine.appsSubtitle")}
          action={
            <div className="flex gap-2">
              {missing.length > 0 && (
                <Button
                  onClick={async () => {
                    for (const a of missing) await installOne(a.name);
                  }}
                  disabled={appBusy !== null}
                >
                  <Download size={14} /> {t("settings.installMissing")} ({missing.length})
                </Button>
              )}
              <Button variant="ghost" onClick={detect} disabled={detecting}>
                {detecting ? (
                  <RefreshCw size={14} className="animate-spin" />
                ) : (
                  <ScanSearch size={14} />
                )}
                {t("machine.detect")}
              </Button>
            </div>
          }
        />
        <Card>
          {(apps ?? []).length === 0 ? (
            <p className="px-4 py-6 text-center text-xs text-slate-400 dark:text-slate-500">
              {t("machine.noApps")}
            </p>
          ) : (
            <ul className="divide-y divide-slate-50 dark:divide-slate-800/60">
              {(apps ?? []).map((a) => (
                <li key={a.name} className="flex items-center gap-3 px-4 py-2">
                  <Package size={15} className="shrink-0 text-slate-400" />
                  <div className="min-w-0 flex-1">
                    <p className="text-[13px] font-medium text-slate-900 dark:text-slate-100">
                      {a.name}
                    </p>
                    <p className="truncate text-[11px] text-slate-400 dark:text-slate-500">
                      {a.winget_id || a.brew_id}
                    </p>
                  </div>
                  <span
                    className={`shrink-0 text-[11px] font-medium ${
                      a.installed === true
                        ? "text-emerald-500"
                        : a.installed === false
                          ? "text-amber-500"
                          : "text-slate-400"
                    }`}
                  >
                    {a.installed === true
                      ? t("settings.appOk")
                      : a.installed === false
                        ? t("settings.appMissing")
                        : t("settings.appUnknown")}
                  </span>
                  {a.installed === false && (
                    <Button
                      variant="subtle"
                      className="!h-7 !px-2 !text-xs"
                      disabled={appBusy !== null}
                      onClick={() => installOne(a.name)}
                    >
                      {appBusy === a.name ? (
                        <RefreshCw size={13} className="animate-spin" />
                      ) : (
                        <Download size={13} />
                      )}
                    </Button>
                  )}
                  <button
                    onClick={() => removeApp(a.name)}
                    className="grid h-7 w-7 shrink-0 place-items-center rounded-md text-slate-300 hover:bg-rose-500/10 hover:text-rose-500 dark:text-slate-600"
                    title={t("common.delete")}
                  >
                    <Trash2 size={13} />
                  </button>
                </li>
              ))}
            </ul>
          )}
        </Card>

        {detected !== null && (
          <Card className="mt-3">
            <div className="flex items-center justify-between gap-3 border-b border-slate-100 px-4 py-2.5 dark:border-slate-800">
              <p className="text-[13px] font-semibold text-slate-700 dark:text-slate-200">
                {t("machine.detectedTitle", { count: filteredDetected.length })}
              </p>
              <SearchInput
                value={detectQuery}
                onChange={(e) => setDetectQuery(e.target.value)}
                placeholder={t("common.search")}
                className="!h-7 w-48 !text-xs"
              />
            </div>
            {filteredDetected.length === 0 ? (
              <p className="px-4 py-5 text-center text-xs text-slate-400 dark:text-slate-500">
                {t("machine.detectedEmpty")}
              </p>
            ) : (
              <ul className="max-h-80 divide-y divide-slate-50 overflow-y-auto dark:divide-slate-800/60">
                {filteredDetected.map((d) => (
                  <li key={d.winget_id || d.brew_id} className="flex items-center gap-3 px-4 py-1.5">
                    <span className="min-w-0 flex-1 truncate text-[13px] text-slate-700 dark:text-slate-200">
                      {d.name}
                      <span className="ml-2 text-[11px] text-slate-400 dark:text-slate-600">
                        {d.winget_id || d.brew_id}
                      </span>
                    </span>
                    <Button
                      variant="subtle"
                      className="!h-6 !px-2 !text-[11px]"
                      onClick={() => addDetected(d)}
                    >
                      {t("machine.addToWorkspace")}
                    </Button>
                  </li>
                ))}
              </ul>
            )}
          </Card>
        )}
      </div>

      {/* Leave */}
      <Card className="flex items-center justify-between gap-4 p-4">
        <div>
          <p className="text-[13px] font-medium text-slate-900 dark:text-slate-100">
            {t("settings.leaveButton")}
          </p>
          <p className="text-xs text-slate-500 dark:text-slate-400">{t("machine.leaveHint")}</p>
        </div>
        <Button variant="danger" onClick={leaveComputer}>
          <LogOut size={14} /> {t("settings.leaveButton")}
        </Button>
      </Card>
    </div>
  );
}
