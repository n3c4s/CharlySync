import { useEffect, useState } from "react";
import {
  Cloud,
  CloudOff,
  Download,
  Lock,
  Package,
  Plug,
  Plus,
  Power,
  RefreshCw,
  Save,
  Trash2,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { useStore } from "../store";
import { api } from "../lib/api";
import { Badge, Button, Card, Input, SectionTitle, Toggle } from "../components/ui";
import { toast } from "../lib/toast";
import { confirmAction } from "../lib/confirm";
import type { AppStatus, RemoteStatus, S3Config } from "../lib/types";

const INTERVALS = [
  { secs: 60, key: "settings.intervalRealtime" },
  { secs: 900, key: "settings.interval15m" },
  { secs: 3600, key: "settings.interval1h" },
  { secs: 21600, key: "settings.interval6h" },
];

const EMPTY_STORAGE: S3Config = {
  provider: "s3",
  bucket: "",
  region: "",
  endpoint: null,
  prefix: "charlysync",
  access_key_id: "",
  enabled: true,
};

function RemoteCard({ remote, onChanged }: { remote: RemoteStatus; onChanged: () => void }) {
  const { t } = useTranslation();
  const [busy, setBusy] = useState(false);

  const run = async (fn: () => Promise<unknown>, successKey?: string) => {
    setBusy(true);
    try {
      await fn();
      if (successKey) toast.success(t(successKey));
      onChanged();
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(false);
    }
  };

  const remove = async () => {
    const ok = await confirmAction({
      title: t("settings.removeRemoteTitle", { name: remote.name }),
      message: t("settings.removeRemoteMessage"),
      danger: true,
      confirmLabel: t("common.delete"),
    });
    if (!ok) return;
    await run(() => api.removeRemote(remote.id), "settings.remoteRemoved");
  };

  return (
    <Card className="p-4">
      <div className="flex items-center justify-between gap-3">
        <div className="flex min-w-0 items-center gap-3">
          <div
            className={`grid h-10 w-10 shrink-0 place-items-center rounded-lg ${
              remote.connected
                ? "bg-emerald-500/15 text-emerald-500"
                : "bg-slate-100 text-slate-400 dark:bg-slate-800 dark:text-slate-500"
            }`}
          >
            {remote.connected ? <Cloud size={18} /> : <CloudOff size={18} />}
          </div>
          <div className="min-w-0">
            <div className="flex items-center gap-2">
              <p className="truncate text-sm font-semibold text-slate-900 dark:text-slate-100">
                {remote.name}
              </p>
              <Badge tone={remote.connected ? "green" : "slate"}>
                {remote.connected ? t("settings.remoteOnline") : t("settings.remoteOffline")}
              </Badge>
            </div>
            <p className="truncate text-xs text-slate-500 dark:text-slate-500">
              {t(`settings.provider_${remote.storage.provider}`)}
              {remote.storage.bucket && ` · ${remote.storage.bucket}`}
              {remote.storage.endpoint && ` · ${remote.storage.endpoint}`}
            </p>
          </div>
        </div>
        <div className="flex shrink-0 items-center gap-2">
          <select
            value={remote.interval_secs === 0 ? 60 : remote.interval_secs}
            onChange={(e) =>
              run(() => api.setRemoteInterval(remote.id, Number(e.target.value)), "settings.intervalSaved")
            }
            disabled={busy}
            className="rounded-lg border border-slate-300 bg-white px-2 py-1.5 text-xs text-slate-700 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-200"
            title={t("settings.intervalTitle")}
          >
            {INTERVALS.map((i) => (
              <option key={i.secs} value={i.secs}>
                {t(i.key)}
              </option>
            ))}
          </select>
          {remote.connected ? (
            <Button variant="ghost" disabled={busy} onClick={() => run(() => api.disconnectRemote(remote.id))}>
              {t("settings.disconnect")}
            </Button>
          ) : (
            <Button
              variant="subtle"
              disabled={busy}
              onClick={() => run(() => api.connectRemote(remote.id), "settings.s3Success")}
            >
              <Plug size={14} /> {t("settings.connect")}
            </Button>
          )}
          <Button variant="danger" disabled={busy} onClick={remove}>
            <Trash2 size={14} />
          </Button>
        </div>
      </div>
    </Card>
  );
}

export function Settings() {
  const { t } = useTranslation();
  const { device, remotes, refreshDevice, refreshTransports } = useStore();

  const [name, setName] = useState("");
  const [savingName, setSavingName] = useState(false);
  const [autostart, setAutostart] = useState(false);

  useEffect(() => {
    api.autostartEnabled().then(setAutostart).catch(() => {});
  }, []);

  useEffect(() => {
    if (device) setName(device.name);
  }, [device]);

  const toggleAutostart = async (next: boolean) => {
    setAutostart(next);
    try {
      await api.setAutostart(next);
    } catch (e) {
      setAutostart(!next);
      toast.error(String(e));
    }
  };

  const [machineProfile, setMachineProfileState] = useState("permanent");
  useEffect(() => {
    api.getMachineProfile().then(setMachineProfileState).catch(() => {});
  }, []);

  const changeProfile = async (profile: string) => {
    setMachineProfileState(profile);
    try {
      await api.setMachineProfile(profile);
    } catch (e) {
      toast.error(String(e));
    }
  };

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

  // ---- Add-connection form -------------------------------------------------
  const [adding, setAdding] = useState(false);
  const [remoteName, setRemoteName] = useState("");
  const [storage, setStorage] = useState<S3Config>({ ...EMPTY_STORAGE });
  const [secret, setSecret] = useState("");
  const [interval, setIntervalSecs] = useState(60);
  const [s3Busy, setS3Busy] = useState(false);

  const set = (patch: Partial<S3Config>) => setStorage((s) => ({ ...s, ...patch }));

  const resetForm = () => {
    setAdding(false);
    setRemoteName("");
    setStorage({ ...EMPTY_STORAGE });
    setSecret("");
    setIntervalSecs(60);
  };

  const saveRemote = async () => {
    setS3Busy(true);
    try {
      await api.addRemote(
        remoteName,
        { ...storage, endpoint: storage.endpoint?.trim() ? storage.endpoint : null },
        secret,
        interval,
      );
      toast.success(t("settings.s3Success"));
      resetForm();
      await refreshTransports();
    } catch (e) {
      toast.error(t("settings.s3Error", { error: String(e) }));
      await refreshTransports();
    } finally {
      setS3Busy(false);
    }
  };

  const formInvalid =
    (storage.provider === "s3" && (!storage.bucket || !storage.region || !storage.access_key_id)) ||
    (storage.provider === "gcs" && !storage.bucket) ||
    (storage.provider === "azure" && (!storage.bucket || !storage.access_key_id)) ||
    (storage.provider === "webdav" && !storage.endpoint?.trim());

  // ---- Workspace apps --------------------------------------------------------
  const [apps, setApps] = useState<AppStatus[] | null>(null);
  const [appBusy, setAppBusy] = useState<string | null>(null);
  const [newApp, setNewApp] = useState({ name: "", winget_id: "", brew_id: "" });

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

  const addApp = async () => {
    if (!newApp.name.trim()) return;
    const list = (apps ?? []).map(({ installed: _i, ...a }) => a);
    list.push({ ...newApp, name: newApp.name.trim() });
    try {
      await api.setWorkspaceApps(list);
      setNewApp({ name: "", winget_id: "", brew_id: "" });
      await refreshApps();
    } catch (e) {
      toast.error(String(e));
    }
  };

  const removeApp = async (name: string) => {
    const list = (apps ?? [])
      .filter((a) => a.name !== name)
      .map(({ installed: _i, ...a }) => a);
    try {
      await api.setWorkspaceApps(list);
      await refreshApps();
    } catch (e) {
      toast.error(String(e));
    }
  };

  const installOne = async (name: string) => {
    setAppBusy(name);
    try {
      await api.installApp(name);
      toast.success(t("settings.appInstalled", { name }));
      await refreshApps();
    } catch (e) {
      toast.error(String(e));
    } finally {
      setAppBusy(null);
    }
  };

  const installMissing = async () => {
    for (const a of apps ?? []) {
      if (a.installed === false) {
        await installOne(a.name);
      }
    }
  };

  // ---- E2E -------------------------------------------------------------------
  const [e2eConfigured, setE2eConfigured] = useState(false);
  const [e2ePass, setE2ePass] = useState("");
  const [e2eBusy, setE2eBusy] = useState(false);

  useEffect(() => {
    api.e2eStatus().then(setE2eConfigured).catch(() => {});
  }, []);

  const saveE2e = async () => {
    setE2eBusy(true);
    try {
      await api.setE2eKey(e2ePass);
      setE2eConfigured(e2ePass.trim().length > 0);
      setE2ePass("");
      toast.success(t("settings.e2eSuccess"));
    } catch (e) {
      toast.error(String(e));
    } finally {
      setE2eBusy(false);
    }
  };

  return (
    <div className="space-y-6">
      <div>
        <SectionTitle title={t("settings.deviceTitle")} subtitle={t("settings.deviceSubtitle")} />
        <Card className="space-y-3 p-4">
          <div>
            <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
              {t("settings.deviceNameLabel")}
            </label>
            <div className="flex gap-2">
              <Input value={name} onChange={(e) => setName(e.target.value)} />
              <Button onClick={saveName} disabled={savingName || !name.trim()}>
                <Save size={15} /> {t("common.save")}
              </Button>
            </div>
          </div>
          <div className="flex flex-wrap items-end justify-between gap-3">
            <div>
              <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
                {t("settings.machineProfile")}
              </label>
              <select
                value={machineProfile}
                onChange={(e) => changeProfile(e.target.value)}
                className="rounded-md border border-slate-200 bg-white px-2.5 py-1.5 text-[13px] text-slate-900 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-100"
              >
                <option value="permanent">{t("settings.profilePermanent")}</option>
                <option value="temporary">{t("settings.profileTemporary")}</option>
                <option value="show">{t("settings.profileShow")}</option>
              </select>
            </div>
            <Button variant="danger" onClick={leaveComputer}>
              {t("settings.leaveButton")}
            </Button>
          </div>
          {machineProfile === "temporary" && (
            <p className="text-xs text-amber-600 dark:text-amber-400">
              {t("settings.temporaryHint")}
            </p>
          )}
        </Card>
      </div>

      <div>
        <SectionTitle title={t("settings.startupTitle")} subtitle={t("settings.startupSubtitle")} />
        <Card className="flex items-center justify-between p-4">
          <div className="flex items-center gap-3">
            <Power
              size={18}
              className={autostart ? "text-emerald-500 dark:text-emerald-400" : "text-slate-400 dark:text-slate-500"}
            />
            <div>
              <p className="text-sm font-medium text-slate-900 dark:text-slate-100">
                {t("settings.autostart")}
              </p>
              <p className="text-xs text-slate-500 dark:text-slate-500">
                {autostart ? t("common.enabled") : t("common.disabled")}
              </p>
            </div>
          </div>
          <Toggle checked={autostart} onChange={toggleAutostart} label={t("settings.autostart")} />
        </Card>
      </div>

      <div>
        <SectionTitle
          title={t("settings.connectionsTitle")}
          subtitle={t("settings.connectionsSubtitle")}
          action={
            !adding ? (
              <Button onClick={() => setAdding(true)}>
                <Plus size={15} /> {t("settings.addConnection")}
              </Button>
            ) : undefined
          }
        />
        <div className="space-y-3">
          {remotes.length === 0 && !adding && (
            <Card className="p-6 text-center text-sm text-slate-500 dark:text-slate-400">
              {t("settings.noConnections")}
            </Card>
          )}
          {remotes.map((r) => (
            <RemoteCard key={r.id} remote={r} onChanged={refreshTransports} />
          ))}

          {adding && (
            <Card className="space-y-3 p-4">
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <div>
                  <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
                    {t("settings.connectionName")}
                  </label>
                  <Input
                    value={remoteName}
                    onChange={(e) => setRemoteName(e.target.value)}
                    placeholder="Backblaze, QNAP casa…"
                  />
                </div>
                <div>
                  <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
                    {t("settings.intervalTitle")}
                  </label>
                  <select
                    value={interval}
                    onChange={(e) => setIntervalSecs(Number(e.target.value))}
                    className="w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-100"
                  >
                    {INTERVALS.map((i) => (
                      <option key={i.secs} value={i.secs}>
                        {t(i.key)}
                      </option>
                    ))}
                  </select>
                </div>
              </div>
              <div>
                <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
                  {t("settings.provider")}
                </label>
                <select
                  value={storage.provider}
                  onChange={(e) => set({ provider: e.target.value as S3Config["provider"] })}
                  className="w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-100"
                >
                  <option value="s3">{t("settings.providerS3")}</option>
                  <option value="gcs">{t("settings.providerGcs")}</option>
                  <option value="azure">{t("settings.providerAzure")}</option>
                  <option value="webdav">{t("settings.providerWebdav")}</option>
                </select>
                <p className="mt-1 text-xs text-slate-400 dark:text-slate-600">
                  {t(`settings.providerHint_${storage.provider}`)}
                </p>
              </div>
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                {storage.provider !== "webdav" && (
                  <div>
                    <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
                      {storage.provider === "azure" ? t("settings.container") : t("settings.bucket")}
                    </label>
                    <Input value={storage.bucket} onChange={(e) => set({ bucket: e.target.value })} placeholder="mi-bucket" />
                  </div>
                )}
                {storage.provider === "s3" && (
                  <div>
                    <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
                      {t("settings.region")}
                    </label>
                    <Input value={storage.region} onChange={(e) => set({ region: e.target.value })} placeholder="us-east-005" />
                  </div>
                )}
                {(storage.provider === "s3" || storage.provider === "webdav") && (
                  <div>
                    <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
                      {storage.provider === "webdav" ? t("settings.webdavUrl") : t("settings.endpoint")}
                    </label>
                    <Input
                      value={storage.endpoint ?? ""}
                      onChange={(e) => set({ endpoint: e.target.value })}
                      placeholder={
                        storage.provider === "webdav"
                          ? "https://nas.local:5006/home"
                          : "https://… (B2, R2, MinIO, QNAP)"
                      }
                    />
                  </div>
                )}
                <div>
                  <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
                    {t("settings.prefix")}
                  </label>
                  <Input value={storage.prefix} onChange={(e) => set({ prefix: e.target.value })} placeholder="charlysync" />
                </div>
                <div>
                  <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
                    {storage.provider === "gcs"
                      ? t("settings.gcsKeyPath")
                      : storage.provider === "azure"
                        ? t("settings.azureAccount")
                        : storage.provider === "webdav"
                          ? t("settings.username")
                          : t("settings.accessKey")}
                  </label>
                  <Input value={storage.access_key_id} onChange={(e) => set({ access_key_id: e.target.value })} />
                </div>
                {storage.provider !== "gcs" && (
                  <div>
                    <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
                      {storage.provider === "webdav" ? t("settings.password") : t("settings.secretKey")}
                      <span className="ml-1 text-slate-400 dark:text-slate-600">{t("settings.secretKeyHint")}</span>
                    </label>
                    <Input type="password" value={secret} onChange={(e) => setSecret(e.target.value)} />
                  </div>
                )}
              </div>
              <div className="flex justify-end gap-2">
                <Button variant="ghost" onClick={resetForm}>
                  {t("common.cancel")}
                </Button>
                <Button onClick={saveRemote} disabled={s3Busy || formInvalid}>
                  <Cloud size={15} /> {s3Busy ? t("settings.connecting") : t("settings.saveAndConnect")}
                </Button>
              </div>
            </Card>
          )}
        </div>
      </div>

      <div>
        <SectionTitle
          title={t("settings.appsTitle")}
          subtitle={t("settings.appsSubtitle")}
          action={
            (apps ?? []).some((a) => a.installed === false) ? (
              <Button onClick={installMissing} disabled={appBusy !== null}>
                <Download size={14} /> {t("settings.installMissing")}
              </Button>
            ) : undefined
          }
        />
        <Card>
          {(apps ?? []).length > 0 && (
            <ul className="divide-y divide-slate-50 dark:divide-slate-800/60">
              {(apps ?? []).map((a) => (
                <li key={a.name} className="flex items-center gap-3 px-4 py-2.5">
                  <Package size={16} className="shrink-0 text-slate-400" />
                  <div className="min-w-0 flex-1">
                    <p className="text-[13px] font-medium text-slate-900 dark:text-slate-100">
                      {a.name}
                    </p>
                    <p className="truncate text-[11px] text-slate-400 dark:text-slate-500">
                      {a.winget_id && `winget: ${a.winget_id}`}
                      {a.winget_id && a.brew_id && " · "}
                      {a.brew_id && `brew: ${a.brew_id}`}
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
          <div className="flex flex-wrap items-center gap-2 border-t border-slate-100 px-4 py-3 dark:border-slate-800">
            <Input
              value={newApp.name}
              onChange={(e) => setNewApp({ ...newApp, name: e.target.value })}
              placeholder={t("settings.appName")}
              className="!w-40 flex-none"
            />
            <Input
              value={newApp.winget_id}
              onChange={(e) => setNewApp({ ...newApp, winget_id: e.target.value })}
              placeholder="winget id (VideoLAN.VLC)"
              className="!w-56 flex-none"
            />
            <Input
              value={newApp.brew_id}
              onChange={(e) => setNewApp({ ...newApp, brew_id: e.target.value })}
              placeholder="brew id (vlc)"
              className="!w-40 flex-none"
            />
            <Button variant="subtle" onClick={addApp} disabled={!newApp.name.trim()}>
              <Plus size={14} /> {t("settings.appAdd")}
            </Button>
          </div>
        </Card>
      </div>

      <div>
        <SectionTitle
          title={t("settings.e2eTitle")}
          subtitle={t("settings.e2eSubtitle")}
          action={
            <Badge tone={e2eConfigured ? "green" : "slate"}>
              <Lock size={12} />
              {e2eConfigured ? t("settings.e2eActive") : t("settings.e2eInactive")}
            </Badge>
          }
        />
        <Card className="space-y-3 p-4">
          <div>
            <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
              {t("settings.e2eKeyLabel")}
            </label>
            <div className="flex gap-2">
              <Input
                type="password"
                value={e2ePass}
                onChange={(e) => setE2ePass(e.target.value)}
                placeholder={e2eConfigured ? t("settings.secretKeySaved") : ""}
              />
              <Button onClick={saveE2e} disabled={e2eBusy || !e2ePass.trim()}>
                <Lock size={15} /> {t("common.save")}
              </Button>
            </div>
          </div>
          <p className="text-xs text-amber-600 dark:text-amber-400">
            {t("settings.e2eWarning")}
          </p>
        </Card>
      </div>
    </div>
  );
}
