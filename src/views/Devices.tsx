import { useState } from "react";
import { MonitorSmartphone, Plus, Trash2, KeyRound } from "lucide-react";
import { useStore } from "../store";
import { api } from "../lib/api";
import {
  Badge,
  Button,
  Card,
  CopyButton,
  EmptyState,
  Input,
  SectionTitle,
} from "../components/ui";
import { shortId } from "../lib/format";

export function Devices() {
  const { device, peers, refreshPeers, refreshDevice } = useStore();
  const [nodeId, setNodeId] = useState("");
  const [label, setLabel] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [joinCode, setJoinCode] = useState("");

  const addPeer = async () => {
    if (!nodeId.trim() || !label.trim()) return;
    setBusy(true);
    setError(null);
    try {
      await api.addPeer(nodeId.trim(), label.trim());
      setNodeId("");
      setLabel("");
      await refreshPeers();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const removePeer = async (id: string) => {
    await api.removePeer(id);
    await refreshPeers();
  };

  const createCluster = async () => {
    await api.createCluster();
    await refreshDevice();
  };

  const joinCluster = async () => {
    if (!joinCode.trim()) return;
    await api.joinCluster(joinCode.trim());
    setJoinCode("");
    await refreshDevice();
  };

  return (
    <div className="space-y-6">
      <div>
        <SectionTitle
          title="Este dispositivo"
          subtitle="Comparte tu identificador para que otros equipos te emparejen."
        />
        <Card className="space-y-4 p-4">
          <div>
            <p className="mb-1 text-xs text-slate-400">Identificador (NodeId)</p>
            <div className="flex items-center gap-2">
              <code className="flex-1 truncate rounded-lg bg-slate-950 px-3 py-2 text-xs text-indigo-200">
                {device?.node_id ?? "…"}
              </code>
              {device?.node_id && <CopyButton value={device.node_id} />}
            </div>
          </div>

          <div className="border-t border-slate-800 pt-4">
            <p className="mb-1 flex items-center gap-1.5 text-xs text-slate-400">
              <KeyRound size={13} /> Clúster
            </p>
            {device?.has_cluster ? (
              <div className="flex items-center gap-2">
                <code className="flex-1 truncate rounded-lg bg-slate-950 px-3 py-2 text-xs text-emerald-200">
                  {device.cluster_code}
                </code>
                {device.cluster_code && <CopyButton value={device.cluster_code} />}
              </div>
            ) : (
              <div className="flex flex-col gap-2 sm:flex-row">
                <Button onClick={createCluster}>Crear clúster</Button>
                <div className="flex flex-1 gap-2">
                  <Input
                    value={joinCode}
                    onChange={(e) => setJoinCode(e.target.value)}
                    placeholder="Pega un código de clúster para unirte"
                  />
                  <Button variant="subtle" onClick={joinCluster}>
                    Unirse
                  </Button>
                </div>
              </div>
            )}
          </div>
        </Card>
      </div>

      <div>
        <SectionTitle
          title="Dispositivos emparejados"
          subtitle="Equipos con los que sincronizas directamente por P2P."
        />
        <Card className="space-y-3 p-4">
          <div className="flex flex-col gap-2 sm:flex-row">
            <Input
              value={nodeId}
              onChange={(e) => setNodeId(e.target.value)}
              placeholder="NodeId del otro dispositivo"
            />
            <Input
              className="sm:max-w-[200px]"
              value={label}
              onChange={(e) => setLabel(e.target.value)}
              placeholder="Nombre (p.ej. Laptop)"
            />
            <Button onClick={addPeer} disabled={busy}>
              <Plus size={15} /> Emparejar
            </Button>
          </div>
          {error && <p className="text-xs text-rose-400">{error}</p>}
        </Card>

        <div className="mt-3 space-y-2">
          {peers.length === 0 ? (
            <EmptyState
              icon={<MonitorSmartphone size={32} />}
              title="Sin dispositivos emparejados"
              hint="Empareja otro equipo pegando su NodeId."
            />
          ) : (
            peers.map((p) => (
              <Card key={p.node_id} className="flex items-center justify-between p-3.5">
                <div className="flex items-center gap-3">
                  <div className="grid h-9 w-9 place-items-center rounded-lg bg-slate-800 text-indigo-300">
                    <MonitorSmartphone size={18} />
                  </div>
                  <div>
                    <p className="text-sm font-medium text-slate-100">{p.label}</p>
                    <p className="text-xs text-slate-500">{shortId(p.node_id, 22)}</p>
                  </div>
                </div>
                <div className="flex items-center gap-2">
                  <Badge tone="indigo">P2P</Badge>
                  <Button variant="danger" onClick={() => removePeer(p.node_id)}>
                    <Trash2 size={14} />
                  </Button>
                </div>
              </Card>
            ))
          )}
        </div>
      </div>
    </div>
  );
}
