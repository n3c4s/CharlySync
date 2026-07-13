import { useEffect, useState } from "react";
import {
  Cloud,
  Folder,
  FolderPlus,
  HardDriveDownload,
  Link2,
  Lock,
  LockOpen,
  RefreshCw,
  Server,
  Trash2,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { homeDir } from "@tauri-apps/api/path";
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
  Toggle,
} from "../components/ui";
import { formatBytes, relativeTime } from "../lib/format";
import { toast } from "../lib/toast";
import { confirmAction } from "../lib/confirm";

export function Folders() {
  const { t } = useTranslation();
  const { folders, refreshFolders, s3Online, remotes } = useStore();
  const [mode, setMode] = useState<null | "new" | "link" | "cloud">(null);
  const [routing, setRouting] = useState<string | null>(null);

  const routingSummary = (list: string[] | null) => {
    if (list === null) return t("folders.allConnections");
    if (list.length === 0) return t("folders.noConnections");
    return remotes
      .filter((r) => list.includes(r.id))
      .map((r) => r.name)
      .join(", ");
  };

  const toggleFolderRemote = async (
    folderId: string,
    current: string[] | null,
    remoteId: string,
  ) => {
    const effective = current === null ? remotes.map((r) => r.id) : [...current];
    const next = effective.includes(remoteId)
      ? effective.filter((id) => id !== remoteId)
      : [...effective, remoteId];
    try {
      await api.setFolderRemotes(folderId, next);
      await refreshFolders();
    } catch (e) {
      toast.error(String(e));
    }
  };

  const setAllRemotes = async (folderId: string, all: boolean) => {
    try {
      await api.setFolderRemotes(folderId, all ? null : []);
      await refreshFolders();
    } catch (e) {
      toast.error(String(e));
    }
  };
  const [path, setPath] = useState("");
  const [label, setLabel] = useState("");
  const [linkId, setLinkId] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [dragOver, setDragOver] = useState(false);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    getCurrentWebview()
      .onDragDropEvent((event) => {
        if (event.payload.type === "enter" || event.payload.type === "over") {
          setDragOver(true);
        } else if (event.payload.type === "leave") {
          setDragOver(false);
        } else if (event.payload.type === "drop") {
          setDragOver(false);
          const dropped = event.payload.paths[0];
          if (dropped) {
            setPath(dropped);
            setLabel(dropped.split(/[\\/]/).filter(Boolean).pop() ?? dropped);
            setMode("new");
          }
        }
      })
      .then((u) => (unlisten = u));
    return () => unlisten?.();
  }, []);

  const toggleEncrypted = async (f: { id: string; label: string; encrypted: boolean }) => {
    const enabling = !f.encrypted;
    const ok = await confirmAction({
      title: enabling
        ? t("folders.encryptConfirmTitle", { label: f.label })
        : t("folders.decryptConfirmTitle", { label: f.label }),
      message: enabling
        ? t("folders.encryptConfirmMessage")
        : t("folders.decryptConfirmMessage"),
      danger: !enabling,
    });
    if (!ok) return;
    try {
      await api.setFolderEncrypted(f.id, enabling);
      await refreshFolders();
      toast.success(
        enabling ? t("folders.encryptOnSuccess") : t("folders.encryptOffSuccess"),
      );
    } catch (e) {
      toast.error(String(e));
    }
  };

  const pick = async () => {
    const dir = await api.pickDirectory();
    if (dir) {
      setPath(dir);
      if (!label) setLabel(dir.split(/[\\/]/).filter(Boolean).pop() ?? dir);
    }
  };

  const reset = () => {
    setMode(null);
    setPath("");
    setLabel("");
    setLinkId("");
    setError(null);
  };

  const openCloudMode = async () => {
    setMode("cloud");
    try {
      const home = await homeDir();
      setPath(`${home}\\Blackpixel Cloud`);
    } catch {
      // The user can still type/choose a path.
    }
  };

  const freeSpace = async (id: string, folderLabel: string) => {
    try {
      const freed = await api.freeSpace(id);
      toast.success(t("folders.freeSpaceSuccess", { count: freed, label: folderLabel }));
    } catch (e) {
      toast.error(String(e));
    }
  };

  const submit = async () => {
    if (mode === "cloud") {
      if (!path) return;
      setBusy(true);
      setError(null);
      try {
        await api.createCloudFolder(path);
        await refreshFolders();
        toast.success(t("folders.cloudCreated"));
        reset();
      } catch (e) {
        setError(String(e));
      } finally {
        setBusy(false);
      }
      return;
    }
    if (!path || !label) return;
    setBusy(true);
    setError(null);
    try {
      if (mode === "link") {
        await api.addLinkedFolder(linkId.trim(), path, label);
      } else {
        await api.addFolder(path, label);
      }
      await refreshFolders();
      toast.success(t("folders.addSuccess", { label }));
      reset();
    } catch (e) {
      setError(String(e));
      toast.error(String(e));
    } finally {
      setBusy(false);
    }
  };

  const remove = async (id: string, folderLabel: string) => {
    const ok = await confirmAction({
      title: t("folders.deleteConfirmTitle"),
      message: t("folders.deleteConfirmMessage", { label: folderLabel }),
      confirmLabel: t("common.delete"),
      danger: true,
    });
    if (!ok) return;
    await api.removeFolder(id);
    await refreshFolders();
    toast.success(t("folders.removeSuccess", { label: folderLabel }));
  };

  const scan = async (id: string) => {
    await api.scanFolder(id);
    await refreshFolders();
  };

  const toggleEnabled = async (id: string, enabled: boolean) => {
    try {
      await api.setFolderEnabled(id, enabled);
      await refreshFolders();
    } catch (e) {
      toast.error(String(e));
    }
  };

  const filtered = folders.filter(
    (f) =>
      f.label.toLowerCase().includes(query.toLowerCase()) ||
      f.path.toLowerCase().includes(query.toLowerCase()),
  );

  return (
    <div
      className={`space-y-5 rounded-xl transition-colors ${
        dragOver ? "outline-dashed outline-2 outline-indigo-500" : ""
      }`}
    >
      {dragOver && (
        <div className="rounded-lg border border-dashed border-indigo-400 bg-indigo-50 px-4 py-2 text-center text-sm font-medium text-indigo-600 dark:border-indigo-500/50 dark:bg-indigo-500/10 dark:text-indigo-300">
          {t("folders.dropHint")}
        </div>
      )}

      <SectionTitle
        title={t("folders.title")}
        subtitle={t("folders.subtitle")}
        action={
          <div className="flex gap-2">
            <Button variant="ghost" onClick={() => setMode("link")}>
              <Link2 size={15} /> {t("folders.link")}
            </Button>
            <Button onClick={() => setMode("new")}>
              <FolderPlus size={15} /> {t("folders.add")}
            </Button>
          </div>
        }
      />

      {s3Online && !folders.some((f) => f.on_demand) && mode !== "cloud" && (
        <Card className="flex items-center justify-between gap-4 border-indigo-200 bg-indigo-50/50 p-4 dark:border-indigo-500/30 dark:bg-indigo-500/10">
          <div className="flex items-center gap-3">
            <div className="grid h-11 w-11 shrink-0 place-items-center rounded-xl bg-indigo-500 text-white">
              <Cloud size={22} />
            </div>
            <div>
              <p className="text-sm font-semibold text-slate-900 dark:text-slate-100">
                Blackpixel Cloud
              </p>
              <p className="text-xs text-slate-500 dark:text-slate-400">
                {t("folders.cloudBannerHint")}
              </p>
            </div>
          </div>
          <Button onClick={openCloudMode}>
            <Cloud size={15} /> {t("folders.cloudCreate")}
          </Button>
        </Card>
      )}

      {mode && (
        <Card className="space-y-3 p-4">
          <p className="text-sm font-medium text-slate-700 dark:text-slate-200">
            {mode === "link"
              ? t("folders.formTitleLink")
              : mode === "cloud"
                ? t("folders.formTitleCloud")
                : t("folders.formTitleNew")}
          </p>
          {mode === "cloud" && (
            <p className="text-xs text-slate-500 dark:text-slate-400">
              {t("folders.cloudHint")}
            </p>
          )}
          {mode === "link" && (
            <div>
              <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
                {t("folders.linkIdLabel")}
              </label>
              <Input
                value={linkId}
                onChange={(e) => setLinkId(e.target.value)}
                placeholder={t("folders.linkIdPlaceholder")}
              />
            </div>
          )}
          <div>
            <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
              {t("folders.pathLabel")}
            </label>
            <div className="flex gap-2">
              <Input
                value={path}
                onChange={(e) => setPath(e.target.value)}
                placeholder={t("folders.pathPlaceholder")}
              />
              <Button variant="subtle" onClick={pick}>
                {t("common.choose")}
              </Button>
            </div>
          </div>
          {mode !== "cloud" && (
            <div>
              <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
                {t("folders.nameLabel")}
              </label>
              <Input
                value={label}
                onChange={(e) => setLabel(e.target.value)}
                placeholder={t("folders.namePlaceholder")}
              />
            </div>
          )}
          {error && <p className="text-xs text-rose-500 dark:text-rose-400">{error}</p>}
          <div className="flex justify-end gap-2">
            <Button variant="ghost" onClick={reset}>
              {t("common.cancel")}
            </Button>
            <Button
              onClick={submit}
              disabled={
                busy ||
                !path ||
                (mode !== "cloud" && (!label || (mode === "link" && !linkId.trim())))
              }
            >
              {busy ? t("common.saving") : t("common.save")}
            </Button>
          </div>
        </Card>
      )}

      {folders.length > 1 && (
        <SearchInput
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder={t("folders.searchPlaceholder")}
        />
      )}

      {folders.length === 0 && !mode ? (
        <EmptyState
          icon={<Folder size={36} />}
          title={t("folders.emptyTitle")}
          hint={t("folders.emptyHint")}
        />
      ) : filtered.length === 0 ? (
        <p className="py-8 text-center text-sm text-slate-500 dark:text-slate-500">
          {t("folders.noResults")}
        </p>
      ) : (
        <div className="space-y-3">
          {filtered.map((f) => (
            <Card key={f.id} className="p-4">
              <div className="flex items-start justify-between gap-4">
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    <Folder size={16} className="text-indigo-500 dark:text-indigo-300" />
                    <p className="truncate text-sm font-semibold text-slate-900 dark:text-slate-100">
                      {f.label}
                    </p>
                    <Badge tone={f.enabled ? "green" : "slate"}>
                      {f.enabled ? t("folders.toggleOn") : t("folders.toggleOff")}
                    </Badge>
                    {f.encrypted && (
                      <Badge tone="indigo">
                        <Lock size={11} /> {t("folders.encrypted")}
                      </Badge>
                    )}
                    {f.on_demand && (
                      <Badge tone="indigo">
                        <Cloud size={11} /> {t("folders.onDemand")}
                      </Badge>
                    )}
                  </div>
                  <p className="mt-1 truncate text-xs text-slate-500 dark:text-slate-500">
                    {f.path}
                  </p>
                  <div className="mt-2 flex items-center gap-3 text-xs text-slate-500 dark:text-slate-400">
                    <span>{t("folders.files", { count: f.stats.file_count })}</span>
                    <span>·</span>
                    <span>{formatBytes(f.stats.total_bytes)}</span>
                    <span>·</span>
                    <span>
                      {f.last_synced_ms
                        ? t("folders.lastSync", { time: relativeTime(f.last_synced_ms) })
                        : t("folders.neverSynced")}
                    </span>
                    <span>·</span>
                    {!f.on_demand && (
                      <>
                        <span className="flex items-center gap-1">
                          <Server size={11} /> {routingSummary(f.remotes)}
                        </span>
                        <span>·</span>
                      </>
                    )}
                    <span className="flex items-center gap-1">
                      {t("common.id")}: <code className="text-slate-600 dark:text-slate-300">{f.id}</code>
                      <CopyButton value={f.id} label="" />
                    </span>
                  </div>
                </div>
                <div className="flex shrink-0 items-center gap-3">
                  <Toggle
                    checked={f.enabled}
                    onChange={(next) => toggleEnabled(f.id, next)}
                    label={f.enabled ? t("folders.toggleOn") : t("folders.toggleOff")}
                  />
                  {f.on_demand ? (
                    <Button
                      variant="ghost"
                      onClick={() => freeSpace(f.id, f.label)}
                      title={t("folders.freeSpaceTitle")}
                    >
                      <HardDriveDownload size={14} /> {t("folders.freeSpace")}
                    </Button>
                  ) : (
                    <>
                      <Button
                        variant={routing === f.id ? "subtle" : "ghost"}
                        onClick={() => setRouting(routing === f.id ? null : f.id)}
                        title={t("folders.routeTitle")}
                      >
                        <Server size={14} />
                      </Button>
                      <Button
                        variant={f.encrypted ? "subtle" : "ghost"}
                        onClick={() => toggleEncrypted(f)}
                        title={f.encrypted ? t("folders.encryptOff") : t("folders.encryptOn")}
                      >
                        {f.encrypted ? <Lock size={14} /> : <LockOpen size={14} />}
                      </Button>
                      <Button variant="ghost" onClick={() => scan(f.id)} title={t("folders.scanTitle")}>
                        <RefreshCw size={14} />
                      </Button>
                    </>
                  )}
                  <Button variant="danger" onClick={() => remove(f.id, f.label)}>
                    <Trash2 size={14} />
                  </Button>
                </div>
              </div>

              {routing === f.id && !f.on_demand && (
                <div className="mt-3 border-t border-dashed border-slate-200 pt-3 dark:border-slate-800">
                  <p className="mb-2 text-xs font-medium text-slate-500 dark:text-slate-400">
                    {t("folders.routeHint")}
                  </p>
                  <div className="flex flex-wrap items-center gap-4">
                    <label className="flex cursor-pointer items-center gap-2 text-sm text-slate-700 dark:text-slate-200">
                      <input
                        type="checkbox"
                        checked={f.remotes === null}
                        onChange={(e) => setAllRemotes(f.id, e.target.checked)}
                        className="h-4 w-4 accent-indigo-500"
                      />
                      {t("folders.allConnections")}
                    </label>
                    {f.remotes !== null &&
                      remotes.map((r) => (
                        <label
                          key={r.id}
                          className="flex cursor-pointer items-center gap-2 text-sm text-slate-700 dark:text-slate-200"
                        >
                          <input
                            type="checkbox"
                            checked={f.remotes?.includes(r.id) ?? false}
                            onChange={() => toggleFolderRemote(f.id, f.remotes, r.id)}
                            className="h-4 w-4 accent-indigo-500"
                          />
                          {r.name}
                        </label>
                      ))}
                  </div>
                  {f.remotes !== null && f.remotes.length === 0 && (
                    <p className="mt-2 text-xs text-amber-600 dark:text-amber-400">
                      {t("folders.noConnectionsHint")}
                    </p>
                  )}
                </div>
              )}
            </Card>
          ))}
        </div>
      )}
    </div>
  );
}
