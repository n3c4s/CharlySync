import { useCallback, useEffect, useState } from "react";
import {
  Check,
  ChevronRight,
  Cloud,
  CloudOff,
  Download,
  Folder,
  File,
  History,
  Home,
  Pencil,
  RefreshCw,
  RotateCcw,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { useStore } from "../store";
import { api } from "../lib/api";
import { formatBytes } from "../lib/format";
import { confirmAction } from "../lib/confirm";
import { Badge, Button, Card, EmptyState, SectionTitle, Skeleton } from "../components/ui";
import { toast } from "../lib/toast";
import type { S3File, S3Listing } from "../lib/types";

/** Explorer path of an entry ("" root has only dirs). */
function entryPath(base: string, name: string) {
  return base ? `${base}/${name}` : name;
}

export function Explorer() {
  const { t } = useTranslation();
  const { s3Online, remotes } = useStore();

  const connected = remotes.filter((r) => r.connected);
  const [remoteId, setRemoteId] = useState<string | null>(null);
  // Keep the selection valid as connections come and go.
  useEffect(() => {
    if (remoteId && !connected.some((r) => r.id === remoteId)) {
      setRemoteId(connected[0]?.id ?? null);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [remotes]);
  const activeRemote = remoteId ?? connected[0]?.id ?? null;

  const [path, setPath] = useState("");
  const [listing, setListing] = useState<S3Listing | null>(null);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [renaming, setRenaming] = useState<{ target: string; value: string } | null>(null);
  const [history, setHistory] = useState<{ target: string; name: string; versions: S3File[] } | null>(null);
  const [trash, setTrash] = useState<S3File[] | null>(null);

  const load = useCallback(async (target: string) => {
    setLoading(true);
    setRenaming(null);
    setTrash(null);
    try {
      const result = await api.s3Browse(activeRemote, target);
      setListing(result);
      setPath(target);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setLoading(false);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [activeRemote]);

  const toggleTrash = async () => {
    if (trash !== null) {
      setTrash(null);
      return;
    }
    setBusy("trash");
    try {
      setTrash(await api.s3ListTrash(activeRemote, path));
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(null);
    }
  };

  const openHistory = async (name: string) => {
    const target = entryPath(path, name);
    setBusy(target);
    try {
      const versions = await api.s3ListVersions(activeRemote, target);
      setHistory({ target, name, versions });
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(null);
    }
  };

  const restore = async (target: string, versionKey: string) => {
    setBusy(target);
    try {
      await api.s3Restore(activeRemote, target, versionKey);
      toast.success(t("explorer.restoreSuccess"));
      setHistory(null);
      await load(path);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(null);
    }
  };

  useEffect(() => {
    // Reload when S3 comes online or the selected connection changes
    // (back to the root: paths differ between connections).
    if (s3Online) load(activeRemote === remoteId ? "" : path || "");
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [s3Online, activeRemote]);

  const enterDir = (dir: string) => load(entryPath(path, dir));

  const crumbs = path ? path.split("/") : [];
  const goToCrumb = (index: number) => load(crumbs.slice(0, index + 1).join("/"));

  const download = async (file: S3File) => {
    const dest = await api.pickSavePath(file.name);
    if (!dest) return;
    setBusy(file.key);
    try {
      await api.s3Download(activeRemote, file.key, dest);
      toast.success(t("explorer.downloadSuccess", { name: file.name }));
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(null);
    }
  };

  const upload = async () => {
    const files = await api.pickFiles();
    if (files.length === 0) return;
    setBusy("upload");
    try {
      await api.s3Upload(activeRemote, path, files);
      toast.success(t("explorer.uploadSuccess", { count: files.length }));
      await load(path);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(null);
    }
  };

  const remove = async (name: string, isDir: boolean) => {
    const target = entryPath(path, name);
    const ok = await confirmAction({
      title: t(isDir ? "explorer.deleteDirTitle" : "explorer.deleteFileTitle"),
      message: t("explorer.deleteMessage", { name }),
      danger: true,
      confirmLabel: t("common.delete"),
    });
    if (!ok) return;
    setBusy(target);
    try {
      await api.s3Delete(activeRemote, target, isDir);
      toast.success(t("explorer.deleteSuccess", { name }));
      await load(path);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(null);
    }
  };

  const submitRename = async (name: string, isDir: boolean) => {
    if (!renaming) return;
    const newName = renaming.value.trim();
    setRenaming(null);
    if (!newName || newName === name) return;
    const target = entryPath(path, name);
    setBusy(target);
    try {
      await api.s3Rename(activeRemote, target, newName, isDir);
      toast.success(t("explorer.renameSuccess", { name: newName }));
      await load(path);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(null);
    }
  };

  if (!s3Online) {
    return (
      <div>
        <SectionTitle title={t("explorer.title")} subtitle={t("explorer.subtitle")} />
        <EmptyState
          icon={<CloudOff size={28} />}
          title={t("explorer.offlineTitle")}
          hint={t("explorer.offlineHint")}
        />
      </div>
    );
  }

  const isEmpty = listing && listing.dirs.length === 0 && listing.files.length === 0;

  const renameEditor = (name: string, isDir: boolean) => (
    <span className="flex min-w-0 flex-1 items-center gap-1.5">
      <input
        autoFocus
        value={renaming?.value ?? ""}
        onChange={(e) => setRenaming({ target: entryPath(path, name), value: e.target.value })}
        onKeyDown={(e) => {
          if (e.key === "Enter") submitRename(name, isDir);
          if (e.key === "Escape") setRenaming(null);
        }}
        className="min-w-0 flex-1 rounded-md border border-indigo-400 bg-white px-2 py-1 text-sm text-slate-900 outline-none dark:bg-slate-900 dark:text-slate-100"
      />
      <button
        onClick={() => submitRename(name, isDir)}
        className="rounded-md p-1 text-emerald-500 hover:bg-slate-100 dark:hover:bg-slate-800"
        title={t("common.save")}
      >
        <Check size={15} />
      </button>
      <button
        onClick={() => setRenaming(null)}
        className="rounded-md p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800"
        title={t("common.cancel")}
      >
        <X size={15} />
      </button>
    </span>
  );

  const rowActions = (name: string, isDir: boolean) => {
    const target = entryPath(path, name);
    return (
      <span className="flex shrink-0 items-center gap-0.5 opacity-0 transition-opacity group-hover:opacity-100">
        {!isDir && (
          <button
            onClick={(e) => {
              e.stopPropagation();
              openHistory(name);
            }}
            disabled={busy !== null}
            className="rounded-md p-1.5 text-slate-400 hover:bg-slate-200/60 hover:text-slate-700 disabled:opacity-40 dark:hover:bg-slate-700 dark:hover:text-slate-200"
            title={t("explorer.history")}
          >
            <History size={14} />
          </button>
        )}
        <button
          onClick={(e) => {
            e.stopPropagation();
            setRenaming({ target, value: name });
          }}
          disabled={busy !== null}
          className="rounded-md p-1.5 text-slate-400 hover:bg-slate-200/60 hover:text-slate-700 disabled:opacity-40 dark:hover:bg-slate-700 dark:hover:text-slate-200"
          title={t("explorer.rename")}
        >
          <Pencil size={14} />
        </button>
        <button
          onClick={(e) => {
            e.stopPropagation();
            remove(name, isDir);
          }}
          disabled={busy !== null}
          className="rounded-md p-1.5 text-slate-400 hover:bg-rose-500/15 hover:text-rose-500 disabled:opacity-40"
          title={t("common.delete")}
        >
          <Trash2 size={14} />
        </button>
      </span>
    );
  };

  return (
    <div>
      <SectionTitle
        title={t("explorer.title")}
        subtitle={t("explorer.subtitle")}
        action={
          connected.length > 1 ? (
            <select
              value={activeRemote ?? ""}
              onChange={(e) => setRemoteId(e.target.value)}
              className="rounded-lg border border-slate-300 bg-white px-2 py-1.5 text-xs font-medium text-slate-700 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-200"
              title={t("explorer.remotePicker")}
            >
              {connected.map((r) => (
                <option key={r.id} value={r.id}>
                  {r.name}
                </option>
              ))}
            </select>
          ) : (
            <Badge tone="green">
              {connected[0]?.name ?? t("explorer.connected")}
            </Badge>
          )
        }
      />

      <Card className="p-4">
        <div className="mb-3 flex items-center justify-between gap-2">
          <nav className="flex min-w-0 flex-wrap items-center gap-1 text-sm">
            <button
              onClick={() => load("")}
              className={`flex items-center gap-1 rounded-md px-2 py-1 transition-colors ${
                path === ""
                  ? "font-medium text-slate-900 dark:text-slate-100"
                  : "text-slate-500 hover:bg-slate-100 hover:text-slate-900 dark:text-slate-400 dark:hover:bg-slate-800 dark:hover:text-slate-100"
              }`}
              title={t("explorer.root")}
            >
              <Home size={14} />
              {t("explorer.root")}
            </button>
            {crumbs.map((crumb, i) => (
              <span key={i} className="flex items-center gap-1">
                <ChevronRight size={13} className="text-slate-400 dark:text-slate-600" />
                <button
                  onClick={() => goToCrumb(i)}
                  className={`rounded-md px-2 py-1 transition-colors ${
                    i === crumbs.length - 1
                      ? "font-medium text-slate-900 dark:text-slate-100"
                      : "text-slate-500 hover:bg-slate-100 hover:text-slate-900 dark:text-slate-400 dark:hover:bg-slate-800 dark:hover:text-slate-100"
                  }`}
                >
                  {crumb}
                </button>
              </span>
            ))}
          </nav>
          <div className="flex shrink-0 items-center gap-2">
            {path !== "" && (
              <Button onClick={upload} disabled={busy !== null}>
                {busy === "upload" ? (
                  <RefreshCw size={14} className="animate-spin" />
                ) : (
                  <Upload size={14} />
                )}
                {t("explorer.upload")}
              </Button>
            )}
            <Button
              variant={trash !== null ? "subtle" : "ghost"}
              onClick={toggleTrash}
              disabled={busy === "trash"}
              title={t("explorer.trash")}
            >
              <Trash2 size={14} />
              {t("explorer.trash")}
            </Button>
            <Button variant="ghost" onClick={() => load(path)} disabled={loading}>
              <RefreshCw size={14} className={loading ? "animate-spin" : ""} />
            </Button>
          </div>
        </div>

        {loading && !listing ? (
          <div className="space-y-2">
            {Array.from({ length: 4 }).map((_, i) => (
              <Skeleton key={i} className="h-10 rounded-lg" />
            ))}
          </div>
        ) : isEmpty ? (
          <EmptyState
            icon={<Cloud size={28} />}
            title={t("explorer.emptyTitle")}
            hint={t("explorer.emptyHint")}
          />
        ) : (
          <ul className="divide-y divide-slate-100 dark:divide-slate-800">
            {listing?.dirs.map((dir) => (
              <li key={dir} className="group flex items-center gap-3 px-2 py-1 text-sm">
                <Folder size={17} className="shrink-0 text-indigo-400" />
                {renaming?.target === entryPath(path, dir) ? (
                  renameEditor(dir, true)
                ) : (
                  <>
                    <button
                      onClick={() => enterDir(dir)}
                      className="min-w-0 flex-1 truncate rounded-md px-1 py-1.5 text-left font-medium text-slate-800 transition-colors hover:text-indigo-600 dark:text-slate-200 dark:hover:text-indigo-300"
                    >
                      {dir}
                    </button>
                    {rowActions(dir, true)}
                  </>
                )}
              </li>
            ))}
            {listing?.files.map((file) => (
              <li key={file.key} className="group flex items-center gap-3 px-2 py-1.5 text-sm">
                <File size={17} className="shrink-0 text-slate-400 dark:text-slate-500" />
                {renaming?.target === entryPath(path, file.name) ? (
                  renameEditor(file.name, false)
                ) : (
                  <>
                    <span className="min-w-0 flex-1 truncate text-slate-800 dark:text-slate-200">
                      {file.name}
                    </span>
                    <span className="shrink-0 text-xs text-slate-500 dark:text-slate-500">
                      {formatBytes(file.size)}
                    </span>
                    <span className="hidden shrink-0 text-xs text-slate-400 dark:text-slate-600 sm:inline">
                      {new Date(file.modified_ms).toLocaleString()}
                    </span>
                    {rowActions(file.name, false)}
                    <button
                      onClick={() => download(file)}
                      disabled={busy !== null}
                      className="shrink-0 rounded-md p-1.5 text-slate-400 hover:bg-slate-200/60 hover:text-indigo-600 disabled:opacity-40 dark:hover:bg-slate-700 dark:hover:text-indigo-300"
                      title={t("explorer.download")}
                    >
                      {busy === file.key ? (
                        <RefreshCw size={14} className="animate-spin" />
                      ) : (
                        <Download size={14} />
                      )}
                    </button>
                  </>
                )}
              </li>
            ))}
          </ul>
        )}

        {trash !== null && (
          <div className="mt-4 border-t border-dashed border-slate-200 pt-3 dark:border-slate-800">
            <p className="mb-2 flex items-center gap-1.5 text-xs font-medium uppercase tracking-wide text-slate-400 dark:text-slate-500">
              <Trash2 size={13} /> {t("explorer.trashSection")}
            </p>
            {trash.length === 0 ? (
              <p className="px-2 py-2 text-sm text-slate-400 dark:text-slate-600">
                {t("explorer.trashEmpty")}
              </p>
            ) : (
              <ul className="divide-y divide-slate-100 dark:divide-slate-800">
                {trash.map((file) => (
                  <li key={file.key} className="flex items-center gap-3 px-2 py-1.5 text-sm">
                    <File size={17} className="shrink-0 text-slate-300 dark:text-slate-700" />
                    <span className="min-w-0 flex-1 truncate text-slate-500 line-through dark:text-slate-500">
                      {file.name}
                    </span>
                    <span className="shrink-0 text-xs text-slate-400 dark:text-slate-600">
                      {formatBytes(file.size)} · {new Date(file.modified_ms).toLocaleString()}
                    </span>
                    <Button
                      variant="subtle"
                      className="!px-2.5 !py-1.5"
                      disabled={busy !== null}
                      onClick={async () => {
                        await restore(entryPath(path, file.name), file.key);
                      }}
                      title={t("explorer.restore")}
                    >
                      <RotateCcw size={14} />
                      {t("explorer.restore")}
                    </Button>
                  </li>
                ))}
              </ul>
            )}
          </div>
        )}
      </Card>

      {history && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4">
          <div className="w-full max-w-lg rounded-xl border border-slate-200 bg-white p-5 shadow-2xl dark:border-slate-800 dark:bg-slate-900">
            <div className="mb-3 flex items-center justify-between">
              <h3 className="flex items-center gap-2 text-sm font-semibold text-slate-900 dark:text-slate-100">
                <History size={16} className="text-indigo-500" />
                {t("explorer.historyTitle", { name: history.name })}
              </h3>
              <button
                onClick={() => setHistory(null)}
                className="rounded-md p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800"
              >
                <X size={16} />
              </button>
            </div>
            {history.versions.length === 0 ? (
              <p className="py-4 text-sm text-slate-500 dark:text-slate-400">
                {t("explorer.historyEmpty")}
              </p>
            ) : (
              <ul className="max-h-80 divide-y divide-slate-100 overflow-y-auto dark:divide-slate-800">
                {history.versions.map((v) => (
                  <li key={v.key} className="flex items-center gap-3 px-1 py-2 text-sm">
                    <span className="min-w-0 flex-1 text-slate-700 dark:text-slate-200">
                      {new Date(v.modified_ms).toLocaleString()}
                    </span>
                    <span className="shrink-0 text-xs text-slate-400 dark:text-slate-500">
                      {formatBytes(v.size)}
                    </span>
                    <button
                      onClick={async () => {
                        const dest = await api.pickSavePath(history.name);
                        if (!dest) return;
                        try {
                          await api.s3Download(activeRemote, v.key, dest);
                          toast.success(t("explorer.downloadSuccess", { name: history.name }));
                        } catch (e) {
                          toast.error(String(e));
                        }
                      }}
                      disabled={busy !== null}
                      className="shrink-0 rounded-md p-1.5 text-slate-400 hover:bg-slate-200/60 hover:text-indigo-600 disabled:opacity-40 dark:hover:bg-slate-700 dark:hover:text-indigo-300"
                      title={t("explorer.download")}
                    >
                      <Download size={14} />
                    </button>
                    <Button
                      variant="subtle"
                      className="!px-2.5 !py-1.5"
                      disabled={busy !== null}
                      onClick={() => restore(history.target, v.key)}
                    >
                      <RotateCcw size={14} />
                      {t("explorer.restore")}
                    </Button>
                  </li>
                ))}
              </ul>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
