import { useState } from "react";
import { MonitorSmartphone, Plus, Trash2, KeyRound } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useStore } from "../store";
import { api } from "../lib/api";
import {
  Badge,
  Button,
  Card,
  CopyButton,
  EmptyState,
  Input,
  SearchInput,
  SectionTitle,
} from "../components/ui";
import { GuestAccess } from "../components/GuestAccess";
import { shortId } from "../lib/format";
import { toast } from "../lib/toast";
import { confirmAction } from "../lib/confirm";

export function Devices() {
  const { t } = useTranslation();
  const { device, peers, refreshPeers, refreshDevice } = useStore();
  const [nodeId, setNodeId] = useState("");
  const [label, setLabel] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [joinCode, setJoinCode] = useState("");
  const [query, setQuery] = useState("");

  const addPeer = async () => {
    if (!nodeId.trim() || !label.trim()) return;
    setBusy(true);
    setError(null);
    try {
      await api.addPeer(nodeId.trim(), label.trim());
      toast.success(t("devices.pairSuccess", { label: label.trim() }));
      setNodeId("");
      setLabel("");
      await refreshPeers();
    } catch (e) {
      setError(String(e));
      toast.error(String(e));
    } finally {
      setBusy(false);
    }
  };

  const removePeer = async (id: string) => {
    const ok = await confirmAction({
      title: t("devices.deleteConfirmTitle"),
      message: t("devices.deleteConfirmMessage", {
        label: peers.find((p) => p.node_id === id)?.label ?? id,
      }),
      confirmLabel: t("common.delete"),
      danger: true,
    });
    if (!ok) return;
    await api.removePeer(id);
    await refreshPeers();
    toast.success(t("devices.removeSuccess"));
  };

  const createCluster = async () => {
    await api.createCluster();
    await refreshDevice();
  };

  const joinCluster = async () => {
    if (!joinCode.trim()) return;
    setError(null);
    try {
      // A guest code opens a few folders and joins nothing, so it is redeemed
      // here rather than treated as membership.
      if (joinCode.trim().startsWith("guest.")) {
        await api.joinGuestInvite(joinCode.trim());
        setJoinCode("");
        toast.success(t("guests.redeemSuccess"));
        return;
      }
      // An invite carries "cluster.nodeid"; a bare cluster code does not.
      if (joinCode.includes(".")) {
        await api.joinInvite(joinCode.trim());
        await refreshPeers();
        toast.success(t("devices.inviteAccepted"));
      } else {
        await api.joinCluster(joinCode.trim());
      }
      setJoinCode("");
      await refreshDevice();
    } catch (e) {
      setError(String(e));
      toast.error(String(e));
    }
  };

  const [invite, setInvite] = useState("");
  const showInvite = async () => {
    try {
      setInvite(await api.inviteCode());
    } catch (e) {
      toast.error(String(e));
    }
  };

  const filtered = peers.filter(
    (p) =>
      p.label.toLowerCase().includes(query.toLowerCase()) ||
      p.node_id.toLowerCase().includes(query.toLowerCase()),
  );

  return (
    <div className="space-y-6">
      <div>
        <SectionTitle
          title={t("devices.thisDevice")}
          subtitle={t("devices.thisDeviceSubtitle")}
        />
        <Card className="space-y-4 p-4">
          <div>
            <p className="mb-1 text-xs text-fg-mute">
              {t("devices.nodeIdLabel")}
            </p>
            <div className="flex items-center gap-2">
              <code className="flex-1 truncate bg-surface-2 px-3 py-2 text-xs text-spray">
                {device?.node_id ?? "…"}
              </code>
              {device?.node_id && <CopyButton value={device.node_id} />}
            </div>
          </div>

          <div className="border-t-2 border-line pt-4">
            <p className="mb-1 flex items-center gap-1.5 text-xs text-fg-mute">
              <KeyRound size={13} /> {t("devices.clusterLabel")}
            </p>
            {device?.has_cluster ? (
              <div className="flex items-center gap-2">
                <code className="flex-1 truncate bg-surface-2 px-3 py-2 text-xs text-term">
                  {device.cluster_code}
                </code>
                {device.cluster_code && <CopyButton value={device.cluster_code} />}
              </div>
            ) : null}

            {device?.has_cluster && (
              <div className="mt-4">
                <p className="mb-1 text-xs text-fg-mute">
                  {t("devices.inviteLabel")}
                </p>
                {invite ? (
                  <div className="flex items-center gap-2">
                    <code className="flex-1 truncate bg-surface-2 px-3 py-2 font-mono text-xs text-spray">
                      {invite}
                    </code>
                    <CopyButton value={invite} />
                  </div>
                ) : (
                  <Button variant="subtle" onClick={showInvite}>
                    {t("devices.inviteShow")}
                  </Button>
                )}
                <p className="mt-1.5 text-[11px] text-fg-mute">
                  {t("devices.inviteHint")}
                </p>
              </div>
            )}

            {!device?.has_cluster && (
              <div className="flex flex-col gap-2 sm:flex-row">
                <Button onClick={createCluster}>{t("devices.createCluster")}</Button>
                <div className="flex flex-1 gap-2">
                  <Input
                    value={joinCode}
                    onChange={(e) => setJoinCode(e.target.value)}
                    placeholder={t("devices.joinPlaceholder")}
                  />
                  <Button variant="subtle" onClick={joinCluster}>
                    {t("devices.join")}
                  </Button>
                </div>
              </div>
            )}
          </div>
        </Card>
      </div>

      <div>
        <SectionTitle
          title={t("devices.pairedTitle")}
          subtitle={t("devices.pairedSubtitle")}
        />
        <Card className="space-y-3 p-4">
          <div className="flex flex-col gap-2 sm:flex-row">
            <Input
              value={nodeId}
              onChange={(e) => setNodeId(e.target.value)}
              placeholder={t("devices.nodeIdPlaceholder")}
            />
            <Input
              className="sm:max-w-[200px]"
              value={label}
              onChange={(e) => setLabel(e.target.value)}
              placeholder={t("devices.namePlaceholder")}
            />
            <Button onClick={addPeer} disabled={busy}>
              <Plus size={15} /> {t("devices.pair")}
            </Button>
          </div>
          {error && <p className="text-xs text-spray">{error}</p>}
        </Card>

        {peers.length > 1 && (
          <div className="mt-3">
            <SearchInput
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder={t("devices.searchPlaceholder")}
            />
          </div>
        )}

        <div className="mt-3 space-y-2">
          {peers.length === 0 ? (
            <EmptyState
              icon={<MonitorSmartphone size={32} />}
              title={t("devices.emptyTitle")}
              hint={t("devices.emptyHint")}
            />
          ) : filtered.length === 0 ? (
            <p className="py-6 text-center text-sm text-fg-mute">
              {t("devices.noResults")}
            </p>
          ) : (
            filtered.map((p) => (
              <Card key={p.node_id} className="flex items-center justify-between p-3.5">
                <div className="flex items-center gap-3">
                  <div className="grid h-9 w-9 place-items-center bg-surface-2 text-spray">
                    <MonitorSmartphone size={18} />
                  </div>
                  <div>
                    <p className="text-sm font-medium text-fg">{p.label}</p>
                    <p className="text-xs text-fg-mute">{shortId(p.node_id, 22)}</p>
                  </div>
                </div>
                <div className="flex items-center gap-2">
                  <Badge tone="spray">P2P</Badge>
                  <Button variant="danger" onClick={() => removePeer(p.node_id)}>
                    <Trash2 size={14} />
                  </Button>
                </div>
              </Card>
            ))
          )}
        </div>
      </div>

      <GuestAccess />
    </div>
  );
}
