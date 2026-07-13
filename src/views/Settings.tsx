import { useEffect, useState } from "react";
import { Cloud, Lock, Power, Save } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useStore } from "../store";
import { api } from "../lib/api";
import { Badge, Button, Card, Input, SectionTitle, Toggle } from "../components/ui";
import { toast } from "../lib/toast";
import type { S3Config } from "../lib/types";

export function Settings() {
  const { t } = useTranslation();
  const { device, s3Config, s3Online, refreshDevice, refreshTransports } =
    useStore();

  const [name, setName] = useState("");
  const [savingName, setSavingName] = useState(false);

  const [autostart, setAutostart] = useState(false);

  useEffect(() => {
    api.autostartEnabled().then(setAutostart).catch(() => {});
  }, []);

  const toggleAutostart = async (next: boolean) => {
    setAutostart(next);
    try {
      await api.setAutostart(next);
    } catch (e) {
      setAutostart(!next);
      toast.error(String(e));
    }
  };

  const [s3, setS3] = useState<S3Config>({
    provider: "s3",
    bucket: "",
    region: "",
    endpoint: null,
    prefix: "charlysync",
    access_key_id: "",
    enabled: true,
  });
  const [secret, setSecret] = useState("");
  const [s3Busy, setS3Busy] = useState(false);

  useEffect(() => {
    if (device) setName(device.name);
  }, [device]);

  useEffect(() => {
    if (s3Config) setS3({ ...s3Config });
  }, [s3Config]);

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

  const saveS3 = async () => {
    setS3Busy(true);
    try {
      await api.setS3Config(
        { ...s3, endpoint: s3.endpoint?.trim() ? s3.endpoint : null },
        secret,
      );
      setSecret("");
      toast.success(t("settings.s3Success"));
      await refreshTransports();
    } catch (e) {
      toast.error(t("settings.s3Error", { error: String(e) }));
    } finally {
      setS3Busy(false);
    }
  };

  const disableS3 = async () => {
    await api.disableS3();
    await refreshTransports();
  };

  const set = (patch: Partial<S3Config>) => setS3((s) => ({ ...s, ...patch }));

  const [syncInterval, setSyncInterval] = useState(60);

  useEffect(() => {
    api.getSyncInterval().then(setSyncInterval).catch(() => {});
  }, []);

  const changeInterval = async (secs: number) => {
    setSyncInterval(secs);
    try {
      await api.setSyncInterval(secs);
      toast.success(t("settings.intervalSaved"));
    } catch (e) {
      toast.error(String(e));
    }
  };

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
        <Card className="p-4">
          <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
            {t("settings.deviceNameLabel")}
          </label>
          <div className="flex gap-2">
            <Input value={name} onChange={(e) => setName(e.target.value)} />
            <Button onClick={saveName} disabled={savingName || !name.trim()}>
              <Save size={15} /> {t("common.save")}
            </Button>
          </div>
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
          title={t("settings.s3Title")}
          subtitle={t("settings.s3Subtitle")}
          action={
            <Badge tone={s3Online ? "green" : "slate"}>
              {s3Online ? t("settings.s3Active") : t("settings.s3Inactive")}
            </Badge>
          }
        />
        <Card className="space-y-3 p-4">
          <div>
            <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
              {t("settings.provider")}
            </label>
            <select
              value={s3.provider}
              onChange={(e) => set({ provider: e.target.value as S3Config["provider"] })}
              className="w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-100"
            >
              <option value="s3">{t("settings.providerS3")}</option>
              <option value="gcs">{t("settings.providerGcs")}</option>
              <option value="azure">{t("settings.providerAzure")}</option>
              <option value="webdav">{t("settings.providerWebdav")}</option>
            </select>
            <p className="mt-1 text-xs text-slate-400 dark:text-slate-600">
              {t(`settings.providerHint_${s3.provider}`)}
            </p>
          </div>
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            {s3.provider !== "webdav" && (
              <div>
                <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
                  {s3.provider === "azure" ? t("settings.container") : t("settings.bucket")}
                </label>
                <Input value={s3.bucket} onChange={(e) => set({ bucket: e.target.value })} placeholder="mi-bucket" />
              </div>
            )}
            {s3.provider === "s3" && (
              <div>
                <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
                  {t("settings.region")}
                </label>
                <Input value={s3.region} onChange={(e) => set({ region: e.target.value })} placeholder="us-east-005" />
              </div>
            )}
            {(s3.provider === "s3" || s3.provider === "webdav") && (
              <div>
                <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
                  {s3.provider === "webdav" ? t("settings.webdavUrl") : t("settings.endpoint")}
                </label>
                <Input
                  value={s3.endpoint ?? ""}
                  onChange={(e) => set({ endpoint: e.target.value })}
                  placeholder={s3.provider === "webdav" ? "https://nas.local:5006/home" : "https://… (B2, R2, MinIO, QNAP)"}
                />
              </div>
            )}
            <div>
              <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
                {t("settings.prefix")}
              </label>
              <Input value={s3.prefix} onChange={(e) => set({ prefix: e.target.value })} placeholder="charlysync" />
            </div>
            <div>
              <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
                {s3.provider === "gcs"
                  ? t("settings.gcsKeyPath")
                  : s3.provider === "azure"
                    ? t("settings.azureAccount")
                    : s3.provider === "webdav"
                      ? t("settings.username")
                      : t("settings.accessKey")}
              </label>
              <Input value={s3.access_key_id} onChange={(e) => set({ access_key_id: e.target.value })} />
            </div>
            {s3.provider !== "gcs" && (
              <div>
                <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
                  {s3.provider === "webdav" ? t("settings.password") : t("settings.secretKey")}
                  <span className="ml-1 text-slate-400 dark:text-slate-600">{t("settings.secretKeyHint")}</span>
                </label>
                <Input
                  type="password"
                  value={secret}
                  onChange={(e) => setSecret(e.target.value)}
                  placeholder={s3Config ? t("settings.secretKeySaved") : ""}
                />
              </div>
            )}
          </div>

          <div className="flex justify-end gap-2">
            {s3Online && (
              <Button variant="ghost" onClick={disableS3}>
                {t("settings.disable")}
              </Button>
            )}
            <Button
              onClick={saveS3}
              disabled={
                s3Busy ||
                (s3.provider === "s3" && (!s3.bucket || !s3.region || !s3.access_key_id)) ||
                (s3.provider === "gcs" && !s3.bucket) ||
                (s3.provider === "azure" && (!s3.bucket || !s3.access_key_id)) ||
                (s3.provider === "webdav" && !s3.endpoint?.trim())
              }
            >
              <Cloud size={15} /> {s3Busy ? t("settings.connecting") : t("settings.saveAndConnect")}
            </Button>
          </div>
        </Card>
      </div>
      <div>
        <SectionTitle
          title={t("settings.intervalTitle")}
          subtitle={t("settings.intervalSubtitle")}
        />
        <Card className="p-4">
          <select
            value={syncInterval}
            onChange={(e) => changeInterval(Number(e.target.value))}
            className="w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-100"
          >
            <option value={60}>{t("settings.intervalRealtime")}</option>
            <option value={900}>{t("settings.interval15m")}</option>
            <option value={3600}>{t("settings.interval1h")}</option>
            <option value={21600}>{t("settings.interval6h")}</option>
          </select>
          <p className="mt-2 text-xs text-slate-400 dark:text-slate-600">
            {t("settings.intervalHint")}
          </p>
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
