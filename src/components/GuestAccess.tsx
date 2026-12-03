import { useCallback, useEffect, useState } from "react";
import { DoorOpen, LogOut, Plus, Trash2, UserPlus } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useStore } from "../store";
import { api } from "../lib/api";
import type { GuestConfig, HostConfig } from "../lib/types";
import {
  Badge,
  Button,
  Card,
  CopyButton,
  EmptyState,
  Input,
  SectionTitle,
  Toggle,
} from "../components/ui";
import { shortId } from "../lib/format";
import { toast } from "../lib/toast";
import { confirmAction } from "../lib/confirm";

/**
 * Guests are the narrow door: a code that opens the folders you ticked and
 * nothing else, as opposed to pairing, which hands over the whole workspace.
 */
export function GuestAccess() {
  const { t } = useTranslation();
  const { folders } = useStore();
  const [guests, setGuests] = useState<GuestConfig[]>([]);
  const [hosts, setHosts] = useState<HostConfig[]>([]);

  const [label, setLabel] = useState("");
  const [picked, setPicked] = useState<string[]>([]);
  const [writable, setWritable] = useState(false);
  const [minted, setMinted] = useState("");
  const [redeemCode, setRedeemCode] = useState("");
  const [busy, setBusy] = useState(false);

  const refresh = useCallback(async () => {
    const [g, h] = await Promise.all([
      api.listGuests().catch(() => [] as GuestConfig[]),
      api.listHosts().catch(() => [] as HostConfig[]),
    ]);
    setGuests(g);
    setHosts(h);
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const togglePick = (id: string) =>
    setPicked((prev) =>
      prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id],
    );

  const mint = async () => {
    if (!label.trim() || picked.length === 0) return;
    setBusy(true);
    try {
      setMinted(await api.createGuestInvite(label.trim(), picked, writable));
      setLabel("");
      setPicked([]);
      setWritable(false);
      await refresh();
      toast.success(t("guests.mintSuccess"));
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(false);
    }
  };

  const redeem = async () => {
    if (!redeemCode.trim()) return;
    setBusy(true);
    try {
      await api.joinGuestInvite(redeemCode.trim());
      setRedeemCode("");
      await refresh();
      toast.success(t("guests.redeemSuccess"));
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(false);
    }
  };

  const revoke = async (guest: GuestConfig) => {
    const ok = await confirmAction({
      title: t("guests.revokeConfirmTitle"),
      message: t("guests.revokeConfirmMessage", { label: guest.label }),
      confirmLabel: t("guests.revoke"),
      danger: true,
    });
    if (!ok) return;
    await api.revokeGuest(guest.token);
    // Leaving a revoked code on screen invites pasting one that no longer works.
    if (minted.includes(guest.token)) setMinted("");
    await refresh();
    toast.success(t("guests.revokeSuccess"));
  };

  const leave = async (host: HostConfig) => {
    const ok = await confirmAction({
      title: t("guests.leaveConfirmTitle"),
      message: t("guests.leaveConfirmMessage", { label: host.label }),
      confirmLabel: t("guests.leave"),
      danger: true,
    });
    if (!ok) return;
    await api.leaveHost(host.node_id);
    await refresh();
  };

  const folderLabel = (id: string) =>
    folders.find((f) => f.id === id)?.label ?? id;

  return (
    <div className="space-y-6">
      <div>
        <SectionTitle
          title={t("guests.title")}
          subtitle={t("guests.subtitle")}
        />

        <Card className="space-y-4 p-4">
          <div className="flex flex-col gap-2 sm:flex-row">
            <Input
              value={label}
              onChange={(e) => setLabel(e.target.value)}
              placeholder={t("guests.namePlaceholder")}
            />
            <Button onClick={mint} disabled={busy || !label.trim() || picked.length === 0}>
              <Plus size={15} /> {t("guests.mint")}
            </Button>
          </div>

          <div>
            <p className="mb-2 font-mono text-[10px] uppercase tracking-[0.18em] text-fg-mute">
              {t("guests.pickFolders")}
            </p>
            {folders.length === 0 ? (
              <p className="font-mono text-[11px] text-fg-mute">
                {t("guests.noFolders")}
              </p>
            ) : (
              <div className="grid gap-1.5 sm:grid-cols-2">
                {folders.map((f) => {
                  const on = picked.includes(f.id);
                  return (
                    <button
                      key={f.id}
                      onClick={() => togglePick(f.id)}
                      aria-pressed={on}
                      className={`flex items-center gap-2 border-2 px-2.5 py-1.5 text-left transition-colors ${
                        on
                          ? "border-spray bg-spray text-white"
                          : "border-line bg-transparent text-fg hover:bg-surface-2"
                      }`}
                    >
                      <span
                        className={`h-2.5 w-2.5 shrink-0 border-2 ${
                          on ? "border-white bg-white" : "border-line"
                        }`}
                      />
                      <span className="truncate font-mono text-[11px]">
                        {f.label}
                      </span>
                    </button>
                  );
                })}
              </div>
            )}
          </div>

          <div className="flex items-center justify-between border-t-2 border-line pt-3">
            <div className="pr-4">
              <p className="text-sm text-fg">{t("guests.writable")}</p>
              <p className="font-mono text-[11px] text-fg-mute">
                {t("guests.writableHint")}
              </p>
            </div>
            <Toggle
              checked={writable}
              onChange={setWritable}
              label={t("guests.writable")}
            />
          </div>

          {minted && (
            <div className="border-t-2 border-line pt-3">
              <p className="mb-1 font-mono text-[10px] uppercase tracking-[0.18em] text-fg-mute">
                {t("guests.codeLabel")}
              </p>
              <div className="flex items-center gap-2">
                <code className="flex-1 truncate bg-surface-2 px-3 py-2 font-mono text-xs text-spray">
                  {minted}
                </code>
                <CopyButton value={minted} />
              </div>
              <p className="mt-1.5 font-mono text-[11px] text-fg-mute">
                {t("guests.codeHint")}
              </p>
            </div>
          )}
        </Card>

        <div className="mt-3 space-y-2">
          {guests.length === 0 ? (
            <EmptyState
              icon={<UserPlus size={32} />}
              title={t("guests.emptyTitle")}
              hint={t("guests.emptyHint")}
              code="ERR_403"
            />
          ) : (
            guests.map((g) => (
              <Card
                key={g.token}
                className="flex items-center justify-between gap-3 p-3.5"
              >
                <div className="flex min-w-0 items-center gap-3">
                  <div className="grid h-9 w-9 shrink-0 place-items-center bg-surface-2 text-spray">
                    <DoorOpen size={18} />
                  </div>
                  <div className="min-w-0">
                    <p className="truncate text-sm font-medium text-fg">
                      {g.label}
                    </p>
                    <p className="truncate font-mono text-[11px] text-fg-mute">
                      {g.folders.map(folderLabel).join(" · ")}
                    </p>
                  </div>
                </div>
                <div className="flex shrink-0 items-center gap-2">
                  {g.writable && <Badge tone="amber">{t("guests.rw")}</Badge>}
                  <Badge tone={g.node_id ? "green" : "slate"}>
                    {g.node_id ? t("guests.active") : t("guests.pending")}
                  </Badge>
                  <Button variant="danger" onClick={() => revoke(g)}>
                    <Trash2 size={14} />
                  </Button>
                </div>
              </Card>
            ))
          )}
        </div>
      </div>

      <div>
        <SectionTitle
          title={t("guests.hostsTitle")}
          subtitle={t("guests.hostsSubtitle")}
        />

        <Card className="p-4">
          <div className="flex flex-col gap-2 sm:flex-row">
            <Input
              value={redeemCode}
              onChange={(e) => setRedeemCode(e.target.value)}
              placeholder={t("guests.redeemPlaceholder")}
            />
            <Button variant="subtle" onClick={redeem} disabled={busy}>
              {t("guests.redeem")}
            </Button>
          </div>
        </Card>

        {hosts.length === 0 ? (
          <p className="mt-3 py-4 text-center font-mono text-[11px] text-fg-mute">
            {t("guests.nothingShared")}
          </p>
        ) : (
          <div className="mt-3 space-y-2">
            {hosts.map((h) => (
              <Card
                key={h.node_id}
                className="flex items-center justify-between gap-3 p-3.5"
              >
                <div className="min-w-0">
                  <p className="truncate text-sm font-medium text-fg">
                    {h.label}
                  </p>
                  <p className="truncate font-mono text-[11px] text-fg-mute">
                    {shortId(h.node_id, 22)}
                  </p>
                </div>
                <Button variant="danger" onClick={() => leave(h)}>
                  <LogOut size={14} />
                </Button>
              </Card>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
