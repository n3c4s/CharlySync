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
import { Button, Card, EmptyState, Input, SearchInput } from "../components/ui";
import { formatBytes, relativeTime } from "../lib/format";
import { toast } from "../lib/toast";
import { confirmAction } from "../lib/confirm";
import type { DiscoveredFolder } from "../lib/types";

export function Folders() {
  const { t } = useTranslation();
  const { folders, refreshFolders, s3Online, remotes, p2pOnline, peers } = useStore();
  // Folders can be adopted from a storage connection or straight from a
  // paired device, so the button follows whichever transport is available.
  const canAdopt = s3Online || (p2pOnline && peers.length > 0);
  const [mode, setMode] = useState<null | "new" | "link" | "cloud">(null);
  const [routing, setRouting] = useState<string | null>(null);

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

  const [rulesDraft, setRulesDraft] = useState<{
    id: string;
    exclude: string;
    include: string;
    backup: boolean;
  } | null>(null);

  const openRules = (f: {
    id: string;
    exclude: string[];
    include: string[];
    backup_mode: boolean;
  }) => {
    setRulesDraft({
      id: f.id,
      exclude: f.exclude.join("\n"),
      include: f.include.join("\n"),
      backup: f.backup_mode,
    });
  };

  const saveRules = async () => {
    if (!rulesDraft) return;
    const lines = (s: string) =>
      s
        .split("\n")
        .map((l) => l.trim())
        .filter(Boolean);
    try {
      await api.setFolderRules(
        rulesDraft.id,
        lines(rulesDraft.exclude),
        lines(rulesDraft.include),
        rulesDraft.backup,
      );
      setRulesDraft(null);
      await refreshFolders();
      toast.success(t("folders.rulesSaved"));
    } catch (e) {
      toast.error(String(e));
    }
  };

  const setFilters = async (
    f: { id: string; dev_mode: boolean; disguise_mode: boolean },
    patch: Partial<{ dev_mode: boolean; disguise_mode: boolean }>,
  ) => {
    const dev = patch.dev_mode ?? f.dev_mode;
    const d3 = patch.disguise_mode ?? f.disguise_mode;
    try {
      await api.setFolderFilters(f.id, dev, d3);
      await refreshFolders();
      toast.success(t("folders.filtersSaved"));
    } catch (e) {
      toast.error(String(e));
    }
  };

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

  // ---- Workspace adoption ("set up this computer") -------------------------
  const [adoptList, setAdoptList] = useState<DiscoveredFolder[] | null>(null);
  const [adoptSelected, setAdoptSelected] = useState<Set<string>>(new Set());
  const [adoptBase, setAdoptBase] = useState("");
  const [adoptBusy, setAdoptBusy] = useState(false);

  const openAdopt = async () => {
    setAdoptBusy(true);
    try {
      const list = await api.fetchWorkspace(null);
      if (list.length === 0) {
        toast.success(t("folders.adoptNothing"));
        return;
      }
      setAdoptList(list);
      setAdoptSelected(new Set(list.map((f) => f.id)));
      try {
        const home = await homeDir();
        setAdoptBase(`${home}\\Blackpixel`);
      } catch {
        // User picks a path manually.
      }
    } catch (e) {
      toast.error(String(e));
    } finally {
      setAdoptBusy(false);
    }
  };

  const submitAdopt = async () => {
    if (!adoptBase || adoptSelected.size === 0) return;
    setAdoptBusy(true);
    try {
      const n = await api.adoptWorkspace(null, adoptBase, [...adoptSelected]);
      toast.success(t("folders.adoptSuccess", { count: n }));
      setAdoptList(null);
      await refreshFolders();
    } catch (e) {
      toast.error(String(e));
    } finally {
      setAdoptBusy(false);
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

  const iconButton =
    "grid h-7 w-7 place-items-center rounded-md text-slate-400 transition-colors hover:bg-slate-200/70 hover:text-slate-700 dark:hover:bg-slate-700/70 dark:hover:text-slate-200";

  return (
    <div
      className={`space-y-4 rounded-xl transition-colors ${
        dragOver ? "outline-dashed outline-2 outline-indigo-500" : ""
      }`}
    >
      {dragOver && (
        <div className="rounded-lg border border-dashed border-indigo-400 bg-indigo-50 px-4 py-2 text-center text-sm font-medium text-indigo-600 dark:border-indigo-500/50 dark:bg-indigo-500/10 dark:text-indigo-300">
          {t("folders.dropHint")}
        </div>
      )}

      {s3Online && !folders.some((f) => f.on_demand) && mode !== "cloud" && (
        <div className="flex items-center justify-between gap-4 rounded-xl bg-gradient-to-br from-indigo-600 to-violet-600 px-5 py-4 text-white shadow-md">
          <div className="flex min-w-0 items-center gap-3">
            <div className="grid h-10 w-10 shrink-0 place-items-center rounded-xl bg-white/15">
              <Cloud size={20} />
            </div>
            <div className="min-w-0">
              <p className="text-sm font-semibold">Blackpixel Cloud</p>
              <p className="truncate text-xs text-white/70">{t("folders.cloudBannerHint")}</p>
            </div>
          </div>
          <Button
            onClick={openCloudMode}
            className="!bg-white !text-indigo-700 hover:!bg-indigo-50"
          >
            {t("folders.cloudCreate")}
          </Button>
        </div>
      )}

      {adoptList && (
        <Card className="space-y-3 p-4">
          <p className="text-[13px] font-semibold text-slate-800 dark:text-slate-100">
            {t("folders.adoptFormTitle")}
          </p>
          <p className="text-xs text-slate-500 dark:text-slate-400">{t("folders.adoptHint")}</p>
          <div>
            <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
              {t("folders.adoptBaseLabel")}
            </label>
            <div className="flex gap-2">
              <Input value={adoptBase} onChange={(e) => setAdoptBase(e.target.value)} />
              <Button
                variant="subtle"
                onClick={async () => {
                  const dir = await api.pickDirectory();
                  if (dir) setAdoptBase(dir);
                }}
              >
                {t("common.choose")}
              </Button>
            </div>
          </div>
          <div className="flex flex-wrap gap-3">
            {adoptList.map((f) => (
              <label
                key={f.id}
                className="flex cursor-pointer items-center gap-1.5 rounded-md border border-slate-200 px-2.5 py-1.5 text-xs text-slate-700 dark:border-slate-700 dark:text-slate-200"
              >
                <input
                  type="checkbox"
                  checked={adoptSelected.has(f.id)}
                  onChange={(e) => {
                    const next = new Set(adoptSelected);
                    if (e.target.checked) next.add(f.id);
                    else next.delete(f.id);
                    setAdoptSelected(next);
                  }}
                  className="h-3.5 w-3.5 accent-indigo-500"
                />
                {f.label}
                {f.encrypted && <Lock size={11} className="text-indigo-400" />}
                <span className="text-slate-400 dark:text-slate-500">
                  {t("folders.adoptSource", { source: f.source })}
                </span>
              </label>
            ))}
          </div>
          <div className="flex justify-end gap-2">
            <Button variant="ghost" onClick={() => setAdoptList(null)}>
              {t("common.cancel")}
            </Button>
            <Button onClick={submitAdopt} disabled={adoptBusy || !adoptBase || adoptSelected.size === 0}>
              {adoptBusy ? t("common.saving") : t("folders.adoptConfirm")}
            </Button>
          </div>
        </Card>
      )}

      {mode && (
        <Card className="space-y-3 p-4">
          <p className="text-[13px] font-semibold text-slate-800 dark:text-slate-100">
            {mode === "link"
              ? t("folders.formTitleLink")
              : mode === "cloud"
                ? t("folders.formTitleCloud")
                : t("folders.formTitleNew")}
          </p>
          {mode === "cloud" && (
            <p className="text-xs text-slate-500 dark:text-slate-400">{t("folders.cloudHint")}</p>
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

      <Card>
        {/* Toolbar */}
        <div className="flex items-center gap-2 border-b border-slate-100 px-3 py-2.5 dark:border-slate-800">
          <h2 className="px-1 text-[13px] font-semibold text-slate-800 dark:text-slate-100">
            {t("folders.title")}
          </h2>
          <div className="ml-auto flex items-center gap-2">
            {folders.length > 1 && (
              <SearchInput
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder={t("folders.searchPlaceholder")}
                className="!h-7 w-52 !text-xs"
              />
            )}
            {canAdopt && (
              <Button
                variant="ghost"
                onClick={openAdopt}
                disabled={adoptBusy}
                className="!h-7 !px-2.5 !text-xs"
                title={t("folders.adoptTitle")}
              >
                <HardDriveDownload size={13} /> {t("folders.adopt")}
              </Button>
            )}
            <Button variant="ghost" onClick={() => setMode("link")} className="!h-7 !px-2.5 !text-xs">
              <Link2 size={13} /> {t("folders.link")}
            </Button>
            <Button onClick={() => setMode("new")} className="!h-7 !px-2.5 !text-xs">
              <FolderPlus size={13} /> {t("folders.add")}
            </Button>
          </div>
        </div>

        {folders.length === 0 ? (
          <div className="p-6">
            <EmptyState
              icon={<Folder size={26} />}
              title={t("folders.emptyTitle")}
              hint={t("folders.emptyHint")}
            />
          </div>
        ) : filtered.length === 0 ? (
          <p className="py-10 text-center text-xs text-slate-400 dark:text-slate-500">
            {t("folders.noResults")}
          </p>
        ) : (
          <ul className="divide-y divide-slate-50 dark:divide-slate-800/60">
            {filtered.map((f) => (
              <li key={f.id} className="group px-3 py-2.5 transition-colors hover:bg-slate-50/70 dark:hover:bg-slate-800/40">
                <div className="flex items-center gap-3">
                  {/* Status icon */}
                  <div className="relative shrink-0">
                    <div
                      className={`grid h-9 w-9 place-items-center rounded-lg ${
                        f.on_demand
                          ? "bg-indigo-500/10 text-indigo-500"
                          : "bg-slate-100 text-slate-500 dark:bg-slate-800 dark:text-slate-400"
                      }`}
                    >
                      {f.on_demand ? <Cloud size={17} /> : <Folder size={17} />}
                    </div>
                    <span
                      className={`absolute -bottom-0.5 -right-0.5 h-3 w-3 rounded-full border-2 border-white dark:border-slate-900 ${
                        f.enabled ? "bg-emerald-500" : "bg-slate-300 dark:bg-slate-600"
                      }`}
                      title={f.enabled ? t("folders.toggleOn") : t("folders.toggleOff")}
                    />
                  </div>

                  {/* Name + path */}
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-1.5">
                      <p className="truncate text-[13px] font-medium text-slate-900 dark:text-slate-100">
                        {f.label}
                      </p>
                      {f.encrypted && <Lock size={11} className="shrink-0 text-indigo-400" />}
                      {f.dev_mode && (
                        <span className="shrink-0 rounded bg-slate-100 px-1 font-mono text-[10px] text-slate-500 dark:bg-slate-800 dark:text-slate-400">
                          {"</>"}
                        </span>
                      )}
                      {f.disguise_mode && (
                        <span className="shrink-0 rounded bg-slate-100 px-1 font-mono text-[10px] text-slate-500 dark:bg-slate-800 dark:text-slate-400">
                          d3
                        </span>
                      )}
                    </div>
                    <p className="truncate text-[11px] text-slate-400 dark:text-slate-500">
                      {f.path}
                    </p>
                  </div>

                  {/* Meta */}
                  <div className="hidden shrink-0 text-right text-[11px] leading-4 text-slate-400 tabular-nums dark:text-slate-500 md:block">
                    <p>
                      {t("folders.files", { count: f.stats.file_count })} ·{" "}
                      {formatBytes(f.stats.total_bytes)}
                    </p>
                    <p>
                      {f.on_demand
                        ? t("folders.onDemand")
                        : `${routingSummary(f.remotes)} · ${
                            f.last_synced_ms
                              ? t("folders.lastSync", { time: relativeTime(f.last_synced_ms) })
                              : t("folders.neverSynced")
                          }`}
                    </p>
                  </div>

                  {/* Actions (revealed on hover) */}
                  <div className="flex shrink-0 items-center gap-0.5 opacity-0 transition-opacity group-hover:opacity-100">
                    {f.on_demand ? (
                      <button
                        className={iconButton}
                        onClick={() => freeSpace(f.id, f.label)}
                        title={t("folders.freeSpaceTitle")}
                      >
                        <HardDriveDownload size={14} />
                      </button>
                    ) : (
                      <>
                        <button
                          className={`${iconButton} ${routing === f.id ? "bg-slate-200/70 text-slate-700 dark:bg-slate-700/70 dark:text-slate-200" : ""}`}
                          onClick={() => setRouting(routing === f.id ? null : f.id)}
                          title={t("folders.routeTitle")}
                        >
                          <Server size={14} />
                        </button>
                        <button
                          className={iconButton}
                          onClick={() => toggleEncrypted(f)}
                          title={f.encrypted ? t("folders.encryptOff") : t("folders.encryptOn")}
                        >
                          {f.encrypted ? <Lock size={14} /> : <LockOpen size={14} />}
                        </button>
                        <button
                          className={iconButton}
                          onClick={() => scan(f.id)}
                          title={t("folders.scanTitle")}
                        >
                          <RefreshCw size={14} />
                        </button>
                      </>
                    )}
                    <button
                      className={`${iconButton} hover:!bg-rose-500/10 hover:!text-rose-500`}
                      onClick={() => remove(f.id, f.label)}
                      title={t("common.delete")}
                    >
                      <Trash2 size={14} />
                    </button>
                  </div>

                  {/* Enabled switch */}
                  <button
                    onClick={() => toggleEnabled(f.id, !f.enabled)}
                    aria-pressed={f.enabled}
                    className={`relative h-[18px] w-8 shrink-0 rounded-full transition-colors ${
                      f.enabled ? "bg-emerald-500" : "bg-slate-300 dark:bg-slate-600"
                    }`}
                    title={f.enabled ? t("folders.toggleOn") : t("folders.toggleOff")}
                  >
                    <span
                      className={`absolute top-0.5 h-3.5 w-3.5 rounded-full bg-white shadow transition-transform ${
                        f.enabled ? "translate-x-[15px]" : "translate-x-0.5"
                      }`}
                    />
                  </button>
                </div>

                {routing === f.id && !f.on_demand && (
                  <div className="ml-12 mt-2 rounded-lg bg-slate-50 px-3 py-2.5 dark:bg-slate-800/50">
                    <p className="mb-2 text-[11px] font-medium text-slate-500 dark:text-slate-400">
                      {t("folders.routeHint")}
                    </p>
                    <div className="flex flex-wrap items-center gap-4">
                      <label className="flex cursor-pointer items-center gap-1.5 text-xs text-slate-700 dark:text-slate-200">
                        <input
                          type="checkbox"
                          checked={f.remotes === null}
                          onChange={(e) => setAllRemotes(f.id, e.target.checked)}
                          className="h-3.5 w-3.5 accent-indigo-500"
                        />
                        {t("folders.allConnections")}
                      </label>
                      {f.remotes !== null &&
                        remotes.map((r) => (
                          <label
                            key={r.id}
                            className="flex cursor-pointer items-center gap-1.5 text-xs text-slate-700 dark:text-slate-200"
                          >
                            <input
                              type="checkbox"
                              checked={f.remotes?.includes(r.id) ?? false}
                              onChange={() => toggleFolderRemote(f.id, f.remotes, r.id)}
                              className="h-3.5 w-3.5 accent-indigo-500"
                            />
                            {r.name}
                          </label>
                        ))}
                    </div>
                    {f.remotes !== null && f.remotes.length === 0 && (
                      <p className="mt-1.5 text-[11px] text-amber-600 dark:text-amber-400">
                        {t("folders.noConnectionsHint")}
                      </p>
                    )}

                    <div className="mt-3 border-t border-slate-200/70 pt-2.5 dark:border-slate-700/50">
                      <p className="mb-2 text-[11px] font-medium text-slate-500 dark:text-slate-400">
                        {t("folders.filtersTitle")}
                      </p>
                      <div className="flex flex-wrap items-center gap-4">
                        <label className="flex cursor-pointer items-center gap-1.5 text-xs text-slate-700 dark:text-slate-200">
                          <input
                            type="checkbox"
                            checked={f.dev_mode}
                            onChange={(e) => setFilters(f, { dev_mode: e.target.checked })}
                            className="h-3.5 w-3.5 accent-indigo-500"
                          />
                          {t("folders.devMode")}
                        </label>
                        <label className="flex cursor-pointer items-center gap-1.5 text-xs text-slate-700 dark:text-slate-200">
                          <input
                            type="checkbox"
                            checked={f.disguise_mode}
                            onChange={(e) => setFilters(f, { disguise_mode: e.target.checked })}
                            className="h-3.5 w-3.5 accent-indigo-500"
                          />
                          {t("folders.disguiseMode")}
                        </label>
                      </div>
                      <p className="mt-1.5 text-[11px] text-slate-400 dark:text-slate-500">
                        {t("folders.filtersHint")}
                      </p>
                    </div>

                    <div className="mt-3 border-t border-slate-200/70 pt-2.5 dark:border-slate-700/50">
                      {rulesDraft?.id === f.id ? (
                        <div className="space-y-2">
                          <label className="flex cursor-pointer items-center gap-1.5 text-xs text-slate-700 dark:text-slate-200">
                            <input
                              type="checkbox"
                              checked={rulesDraft.backup}
                              onChange={(e) =>
                                setRulesDraft({ ...rulesDraft, backup: e.target.checked })
                              }
                              className="h-3.5 w-3.5 accent-indigo-500"
                            />
                            {t("folders.backupMode")}
                          </label>
                          <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                            <div>
                              <p className="mb-1 text-[11px] text-slate-500 dark:text-slate-400">
                                {t("folders.excludeLabel")}
                              </p>
                              <textarea
                                value={rulesDraft.exclude}
                                onChange={(e) =>
                                  setRulesDraft({ ...rulesDraft, exclude: e.target.value })
                                }
                                rows={3}
                                placeholder={"*.mov\nrender/**\n*.tmp"}
                                className="w-full rounded-md border border-slate-200 bg-white px-2 py-1.5 font-mono text-[11px] text-slate-800 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-200"
                              />
                            </div>
                            <div>
                              <p className="mb-1 text-[11px] text-slate-500 dark:text-slate-400">
                                {t("folders.includeLabel")}
                              </p>
                              <textarea
                                value={rulesDraft.include}
                                onChange={(e) =>
                                  setRulesDraft({ ...rulesDraft, include: e.target.value })
                                }
                                rows={3}
                                placeholder={"01_Show_File\nDocs/plantillas"}
                                className="w-full rounded-md border border-slate-200 bg-white px-2 py-1.5 font-mono text-[11px] text-slate-800 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-200"
                              />
                            </div>
                          </div>
                          <div className="flex justify-end gap-2">
                            <Button
                              variant="ghost"
                              className="!h-6 !px-2 !text-[11px]"
                              onClick={() => setRulesDraft(null)}
                            >
                              {t("common.cancel")}
                            </Button>
                            <Button className="!h-6 !px-2 !text-[11px]" onClick={saveRules}>
                              {t("common.save")}
                            </Button>
                          </div>
                        </div>
                      ) : (
                        <button
                          onClick={() => openRules(f)}
                          className="text-[11px] font-medium text-indigo-500 hover:text-indigo-400"
                        >
                          {t("folders.advancedRules")}
                          {(f.exclude.length > 0 || f.include.length > 0 || f.backup_mode) &&
                            " · " + t("folders.rulesActive")}
                        </button>
                      )}
                    </div>
                  </div>
                )}
              </li>
            ))}
          </ul>
        )}
      </Card>
    </div>
  );
}
