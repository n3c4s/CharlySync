import { useEffect, useState } from "react";
import { Cloud, Power, Save } from "lucide-react";
import { useStore } from "../store";
import { api } from "../lib/api";
import { Badge, Button, Card, Input, SectionTitle } from "../components/ui";
import type { S3Config } from "../lib/types";

export function Settings() {
  const { device, s3Config, s3Online, refreshDevice, refreshTransports } =
    useStore();

  const [name, setName] = useState("");
  const [savingName, setSavingName] = useState(false);

  const [autostart, setAutostart] = useState(false);

  useEffect(() => {
    api.autostartEnabled().then(setAutostart).catch(() => {});
  }, []);

  const toggleAutostart = async () => {
    const next = !autostart;
    setAutostart(next);
    try {
      await api.setAutostart(next);
    } catch {
      setAutostart(!next);
    }
  };

  const [s3, setS3] = useState<S3Config>({
    bucket: "",
    region: "",
    endpoint: null,
    prefix: "charlysync",
    access_key_id: "",
    enabled: true,
  });
  const [secret, setSecret] = useState("");
  const [s3Busy, setS3Busy] = useState(false);
  const [s3Msg, setS3Msg] = useState<string | null>(null);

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
    } finally {
      setSavingName(false);
    }
  };

  const saveS3 = async () => {
    setS3Busy(true);
    setS3Msg(null);
    try {
      await api.setS3Config(
        { ...s3, endpoint: s3.endpoint?.trim() ? s3.endpoint : null },
        secret,
      );
      setSecret("");
      setS3Msg("Conectado correctamente.");
      await refreshTransports();
    } catch (e) {
      setS3Msg(`Error: ${e}`);
    } finally {
      setS3Busy(false);
    }
  };

  const disableS3 = async () => {
    await api.disableS3();
    await refreshTransports();
  };

  const set = (patch: Partial<S3Config>) => setS3((s) => ({ ...s, ...patch }));

  return (
    <div className="space-y-6">
      <div>
        <SectionTitle title="Dispositivo" subtitle="Nombre visible para tus otros equipos." />
        <Card className="p-4">
          <label className="mb-1 block text-xs text-slate-400">Nombre del dispositivo</label>
          <div className="flex gap-2">
            <Input value={name} onChange={(e) => setName(e.target.value)} />
            <Button onClick={saveName} disabled={savingName || !name.trim()}>
              <Save size={15} /> Guardar
            </Button>
          </div>
        </Card>
      </div>

      <div>
        <SectionTitle title="Inicio con Windows" subtitle="Arranca Blackpixel Sync minimizado en la bandeja al iniciar sesión." />
        <Card className="flex items-center justify-between p-4">
          <div className="flex items-center gap-3">
            <Power size={18} className={autostart ? "text-emerald-400" : "text-slate-500"} />
            <div>
              <p className="text-sm font-medium text-slate-100">Arranque automático</p>
              <p className="text-xs text-slate-500">
                {autostart ? "Activado" : "Desactivado"}
              </p>
            </div>
          </div>
          <button
            onClick={toggleAutostart}
            className={`relative h-6 w-11 rounded-full transition-colors ${autostart ? "bg-indigo-500" : "bg-slate-700"}`}
            aria-label="Alternar arranque automático"
          >
            <span
              className={`absolute top-0.5 h-5 w-5 rounded-full bg-white transition-transform ${autostart ? "translate-x-5" : "translate-x-0.5"}`}
            />
          </button>
        </Card>
      </div>

      <div>
        <SectionTitle
          title="Relevo S3"
          subtitle="Usa un bucket S3 como peer siempre disponible cuando tus equipos no coinciden encendidos."
          action={<Badge tone={s3Online ? "green" : "slate"}>{s3Online ? "activo" : "inactivo"}</Badge>}
        />
        <Card className="space-y-3 p-4">
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <div>
              <label className="mb-1 block text-xs text-slate-400">Bucket</label>
              <Input value={s3.bucket} onChange={(e) => set({ bucket: e.target.value })} placeholder="mi-bucket" />
            </div>
            <div>
              <label className="mb-1 block text-xs text-slate-400">Región</label>
              <Input value={s3.region} onChange={(e) => set({ region: e.target.value })} placeholder="eu-west-1" />
            </div>
            <div>
              <label className="mb-1 block text-xs text-slate-400">Endpoint (opcional, S3-compatible)</label>
              <Input
                value={s3.endpoint ?? ""}
                onChange={(e) => set({ endpoint: e.target.value })}
                placeholder="https://… (R2, MinIO)"
              />
            </div>
            <div>
              <label className="mb-1 block text-xs text-slate-400">Prefijo</label>
              <Input value={s3.prefix} onChange={(e) => set({ prefix: e.target.value })} placeholder="charlysync" />
            </div>
            <div>
              <label className="mb-1 block text-xs text-slate-400">Access Key ID</label>
              <Input value={s3.access_key_id} onChange={(e) => set({ access_key_id: e.target.value })} />
            </div>
            <div>
              <label className="mb-1 block text-xs text-slate-400">
                Secret Access Key
                <span className="ml-1 text-slate-600">(se guarda en el almacén seguro de Windows)</span>
              </label>
              <Input
                type="password"
                value={secret}
                onChange={(e) => setSecret(e.target.value)}
                placeholder={s3Config ? "•••••••• (guardado)" : ""}
              />
            </div>
          </div>

          {s3Msg && (
            <p className={`text-xs ${s3Msg.startsWith("Error") ? "text-rose-400" : "text-emerald-400"}`}>
              {s3Msg}
            </p>
          )}

          <div className="flex justify-end gap-2">
            {s3Online && (
              <Button variant="ghost" onClick={disableS3}>
                Desactivar
              </Button>
            )}
            <Button
              onClick={saveS3}
              disabled={s3Busy || !s3.bucket || !s3.region || !s3.access_key_id}
            >
              <Cloud size={15} /> {s3Busy ? "Conectando…" : "Guardar y conectar"}
            </Button>
          </div>
        </Card>
      </div>
    </div>
  );
}
