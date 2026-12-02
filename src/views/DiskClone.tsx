import { useEffect, useRef, useState } from "react";
import {
  AlertTriangle,
  Ban,
  CheckCircle2,
  Copy,
  Cpu,
  Expand,
  FolderOpen,
  HardDrive,
  ImageDown,
  RefreshCw,
  ShieldCheck,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { api } from "../lib/api";
import { formatBytes } from "../lib/format";
import { Button, Card, EmptyState, SectionTitle, Toggle } from "../components/ui";
import { toast } from "../lib/toast";
import { confirmAction } from "../lib/confirm";
import type { CloneProgress, DriveInfo, PhysicalDisk } from "../lib/types";

const ACTIVE_PHASES = ["scanning", "copying"];

function driveOption(d: DriveInfo, t: (k: string) => string): string {
  const label = d.label || t("clone.noLabel");
  return `${d.letter} — ${label} · ${formatBytes(d.total)} (${formatBytes(d.free)} ${t("clone.freeShort")})`;
}

export function DiskClone() {
  const { t } = useTranslation();

  // ---- Drives & disks --------------------------------------------------------
  const [drives, setDrives] = useState<DriveInfo[] | null>(null);
  const [disks, setDisks] = useState<PhysicalDisk[]>([]);
  const [unsupported, setUnsupported] = useState(false);

  const refresh = async () => {
    try {
      setDrives(await api.listDrives());
      setDisks(await api.listPhysicalDisks());
    } catch {
      setUnsupported(true);
    }
  };
  useEffect(() => {
    refresh();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // ---- Clone form ------------------------------------------------------------
  const [source, setSource] = useState("");
  const [dest, setDest] = useState("");
  const [customDest, setCustomDest] = useState<string | null>(null);
  const [verify, setVerify] = useState(true);

  // ---- Progress (event-driven; restored on remount) --------------------------
  const [progress, setProgress] = useState<CloneProgress | null>(null);
  const startRef = useRef<{ t: number; bytes: number } | null>(null);

  useEffect(() => {
    api.cloneProgress().then((p) => {
      if (p.phase && p.phase !== "idle") setProgress(p);
    }).catch(() => {});
    const un = api.onCloneEvent(setProgress);
    return () => {
      un.then((f) => f());
    };
  }, []);

  const running = progress !== null && ACTIVE_PHASES.includes(progress.phase);

  // Rough speed / ETA from the first "copying" sample onwards.
  useEffect(() => {
    if (progress?.phase === "copying" && !startRef.current) {
      startRef.current = { t: Date.now(), bytes: progress.bytes_done };
    }
    if (!running) startRef.current = null;
  }, [progress, running]);

  const eta = (() => {
    if (!progress || progress.phase !== "copying" || !startRef.current) return null;
    const elapsed = (Date.now() - startRef.current.t) / 1000;
    const moved = progress.bytes_done - startRef.current.bytes;
    if (elapsed < 3 || moved <= 0) return null;
    const rate = moved / elapsed;
    const remaining = (progress.bytes_total - progress.bytes_done) / rate;
    const mins = Math.round(remaining / 60);
    return { rate, text: mins < 1 ? t("clone.etaSoon") : t("clone.eta", { mins }) };
  })();

  const start = async () => {
    const destPath = customDest ?? (dest ? `${dest}\\` : "");
    if (!source || !destPath) return;
    const ok = await confirmAction({
      title: t("clone.confirmTitle"),
      message: t("clone.confirmMessage", { source, dest: destPath }),
      confirmLabel: t("clone.confirmStart"),
    });
    if (!ok) return;
    try {
      await api.startDiskClone(`${source}\\`, destPath, verify);
    } catch (e) {
      toast.error(String(e));
    }
  };

  const pickDestFolder = async () => {
    const picked = await api.pickDirectory();
    if (picked) {
      setCustomDest(picked);
      setDest("");
    }
  };

  // ---- System-disk wizard ----------------------------------------------------
  const [imageTarget, setImageTarget] = useState("");
  const [imaging, setImaging] = useState(false);
  const [extendLetter, setExtendLetter] = useState("");
  const [extending, setExtending] = useState(false);

  const systemDrive = (drives ?? []).find((d) => d.is_system);

  const createImage = async () => {
    if (!imageTarget) return;
    const ok = await confirmAction({
      title: t("clone.imageConfirmTitle"),
      message: t("clone.imageConfirmMessage", { target: imageTarget }),
      confirmLabel: t("clone.imageConfirmStart"),
    });
    if (!ok) return;
    setImaging(true);
    try {
      await api.createSystemImage(imageTarget);
      toast.success(t("clone.imageDone"));
    } catch (e) {
      toast.error(String(e));
    } finally {
      setImaging(false);
    }
  };

  const extend = async () => {
    if (!extendLetter) return;
    setExtending(true);
    try {
      const out = await api.extendPartition(extendLetter);
      toast.success(
        out.includes("ALREADY_MAX") ? t("clone.extendAlreadyMax") : t("clone.extendDone"),
      );
      await refresh();
    } catch (e) {
      toast.error(String(e));
    } finally {
      setExtending(false);
    }
  };

  if (unsupported) {
    return (
      <EmptyState
        icon={<HardDrive size={28} />}
        title={t("clone.unsupportedTitle")}
        hint={t("clone.unsupportedHint")}
      />
    );
  }

  const selectClass =
    "h-8 w-full rounded-md border border-slate-200 bg-white px-2 text-[13px] text-slate-900 outline-none focus:border-indigo-400 dark:border-slate-700 dark:bg-slate-950/60 dark:text-slate-100";
  const pct =
    progress && progress.bytes_total > 0
      ? Math.min(100, (progress.bytes_done / progress.bytes_total) * 100)
      : 0;

  return (
    <div className="space-y-4">
      <SectionTitle
        title={t("clone.title")}
        subtitle={t("clone.subtitle")}
        action={
          <Button variant="ghost" onClick={refresh}>
            <RefreshCw size={14} /> {t("clone.refresh")}
          </Button>
        }
      />

      {/* ---- Data-disk clone ---- */}
      <Card className="space-y-4 p-4">
        <div className="flex items-center gap-2">
          <Copy size={15} className="text-indigo-500" />
          <p className="text-[13px] font-semibold text-slate-900 dark:text-slate-100">
            {t("clone.dataTitle")}
          </p>
        </div>
        <p className="text-xs text-slate-500 dark:text-slate-400">{t("clone.dataHint")}</p>

        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <div>
            <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
              {t("clone.sourceLabel")}
            </label>
            <select
              className={selectClass}
              value={source}
              onChange={(e) => setSource(e.target.value)}
              disabled={running}
            >
              <option value="">{t("clone.pickDrive")}</option>
              {(drives ?? [])
                .filter((d) => d.kind !== "cdrom")
                .map((d) => (
                  <option key={d.letter} value={d.letter}>
                    {driveOption(d, t)}
                    {d.is_system ? ` · ${t("clone.systemTag")}` : ""}
                  </option>
                ))}
            </select>
          </div>
          <div>
            <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
              {t("clone.destLabel")}
            </label>
            <div className="flex gap-2">
              {customDest === null ? (
                <select
                  className={selectClass}
                  value={dest}
                  onChange={(e) => setDest(e.target.value)}
                  disabled={running}
                >
                  <option value="">{t("clone.pickDrive")}</option>
                  {(drives ?? [])
                    .filter((d) => d.kind === "fixed" || d.kind === "removable")
                    .filter((d) => d.letter !== source)
                    .map((d) => (
                      <option key={d.letter} value={d.letter}>
                        {driveOption(d, t)}
                      </option>
                    ))}
                </select>
              ) : (
                <p className="flex h-8 min-w-0 flex-1 items-center truncate rounded-md border border-slate-200 bg-slate-50 px-2 text-[12px] text-slate-700 dark:border-slate-700 dark:bg-slate-950/60 dark:text-slate-300">
                  {customDest}
                </p>
              )}
              <Button
                variant="ghost"
                className="shrink-0"
                onClick={customDest === null ? pickDestFolder : () => setCustomDest(null)}
                disabled={running}
                title={t("clone.pickFolder")}
              >
                <FolderOpen size={14} />
                {customDest === null ? t("clone.pickFolder") : t("common.cancel")}
              </Button>
            </div>
          </div>
        </div>

        {source && (drives ?? []).find((d) => d.letter === source)?.is_system && (
          <div className="flex items-start gap-2 rounded-md border border-amber-300/60 bg-amber-50 px-3 py-2 text-xs text-amber-800 dark:border-amber-500/30 dark:bg-amber-500/10 dark:text-amber-300">
            <AlertTriangle size={14} className="mt-0.5 shrink-0" />
            {t("clone.systemSourceWarning")}
          </div>
        )}

        <div className="flex items-center justify-between gap-4">
          <div className="flex items-center gap-2.5">
            <Toggle checked={verify} onChange={setVerify} label={t("clone.verify")} />
            <div>
              <p className="text-[13px] text-slate-800 dark:text-slate-200">
                <ShieldCheck size={13} className="mr-1 inline text-emerald-500" />
                {t("clone.verify")}
              </p>
              <p className="text-[11px] text-slate-500 dark:text-slate-400">
                {t("clone.verifyHint")}
              </p>
            </div>
          </div>
          {running ? (
            <Button variant="danger" onClick={() => api.cancelDiskClone()}>
              <Ban size={14} /> {t("common.cancel")}
            </Button>
          ) : (
            <Button onClick={start} disabled={!source || (!dest && customDest === null)}>
              <Copy size={14} /> {t("clone.start")}
            </Button>
          )}
        </div>

        {/* Progress */}
        {progress && progress.phase !== "idle" && progress.phase !== "" && (
          <div className="space-y-2 rounded-lg border border-slate-200 p-3 dark:border-slate-800">
            <div className="flex items-center justify-between text-[12px]">
              <p className="font-medium text-slate-800 dark:text-slate-200">
                {progress.phase === "scanning" && (
                  <>
                    <RefreshCw size={12} className="mr-1.5 inline animate-spin" />
                    {t("clone.phaseScanning")}
                  </>
                )}
                {progress.phase === "copying" && (
                  <>
                    <RefreshCw size={12} className="mr-1.5 inline animate-spin" />
                    {t("clone.phaseCopying")}
                  </>
                )}
                {progress.phase === "done" && (
                  <span className="text-emerald-600 dark:text-emerald-400">
                    <CheckCircle2 size={13} className="mr-1.5 inline" />
                    {t("clone.phaseDone")}
                  </span>
                )}
                {progress.phase === "error" && (
                  <span className="text-amber-600 dark:text-amber-400">
                    <AlertTriangle size={13} className="mr-1.5 inline" />
                    {t("clone.phaseErrors", { count: progress.error_count })}
                  </span>
                )}
                {progress.phase === "cancelled" && (
                  <span className="text-slate-500">{t("clone.phaseCancelled")}</span>
                )}
              </p>
              <p className="text-slate-500 dark:text-slate-400">
                {formatBytes(progress.bytes_done)} / {formatBytes(progress.bytes_total)}
                {eta && (
                  <span className="ml-2">
                    · {formatBytes(eta.rate)}/s · {eta.text}
                  </span>
                )}
              </p>
            </div>
            <div className="h-2 overflow-hidden rounded-full bg-slate-100 dark:bg-slate-800">
              <div
                className={`h-full rounded-full transition-all ${
                  progress.phase === "done"
                    ? "bg-emerald-500"
                    : progress.phase === "error"
                      ? "bg-amber-500"
                      : "bg-indigo-500"
                }`}
                style={{ width: `${progress.phase === "scanning" ? 100 : pct}%` }}
              />
            </div>
            <div className="flex flex-wrap gap-x-4 gap-y-1 text-[11px] text-slate-500 dark:text-slate-400">
              <span>
                {t("clone.statFiles", {
                  done: progress.files_done.toLocaleString(),
                  total: progress.files_total.toLocaleString(),
                })}
              </span>
              {progress.files_skipped > 0 && (
                <span>{t("clone.statSkipped", { count: progress.files_skipped })}</span>
              )}
              {progress.verified > 0 && (
                <span className="text-emerald-600 dark:text-emerald-400">
                  {t("clone.statVerified", { count: progress.verified })}
                </span>
              )}
              {progress.verify_failed > 0 && (
                <span className="text-rose-500">
                  {t("clone.statVerifyFailed", { count: progress.verify_failed })}
                </span>
              )}
            </div>
            {running && progress.current && (
              <p className="truncate text-[11px] text-slate-400 dark:text-slate-500">
                {progress.current}
              </p>
            )}
            {progress.errors.length > 0 && (
              <details className="text-[11px] text-slate-500 dark:text-slate-400">
                <summary className="cursor-pointer select-none">
                  {t("clone.errorList", { count: progress.error_count })}
                </summary>
                <ul className="mt-1 max-h-40 space-y-0.5 overflow-y-auto">
                  {progress.errors.map((e, i) => (
                    <li key={i} className="truncate" title={e}>
                      {e}
                    </li>
                  ))}
                </ul>
              </details>
            )}
          </div>
        )}
      </Card>

      {/* ---- System-disk wizard ---- */}
      <Card className="space-y-4 p-4">
        <div className="flex items-center gap-2">
          <Cpu size={15} className="text-indigo-500" />
          <p className="text-[13px] font-semibold text-slate-900 dark:text-slate-100">
            {t("clone.systemTitle")}
          </p>
        </div>
        <p className="text-xs text-slate-500 dark:text-slate-400">
          {t("clone.systemHint", { drive: systemDrive?.letter ?? "C:" })}
        </p>

        {disks.length > 0 && (
          <ul className="divide-y divide-slate-50 rounded-lg border border-slate-100 dark:divide-slate-800/60 dark:border-slate-800">
            {disks.map((d) => (
              <li key={d.number} className="flex items-center gap-3 px-3 py-2">
                <HardDrive size={14} className="shrink-0 text-slate-400" />
                <div className="min-w-0 flex-1">
                  <p className="truncate text-[13px] text-slate-800 dark:text-slate-200">
                    {t("clone.diskN", { n: d.number })} · {d.name}
                  </p>
                  <p className="text-[11px] text-slate-400 dark:text-slate-500">
                    {formatBytes(d.size)} · {d.bus} · {d.partition_style}
                  </p>
                </div>
                {(d.is_boot || d.is_system) && (
                  <span className="shrink-0 rounded-full bg-indigo-500/10 px-2 py-0.5 text-[11px] font-medium text-indigo-500">
                    {t("clone.bootDisk")}
                  </span>
                )}
              </li>
            ))}
          </ul>
        )}

        <ol className="list-decimal space-y-1 pl-5 text-xs text-slate-600 dark:text-slate-300">
          <li>{t("clone.step1")}</li>
          <li>{t("clone.step2")}</li>
          <li>{t("clone.step3")}</li>
        </ol>

        {/* Create system image */}
        <div className="flex flex-wrap items-end gap-2 rounded-lg border border-slate-100 p-3 dark:border-slate-800">
          <div className="min-w-52 flex-1">
            <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
              {t("clone.imageTargetLabel")}
            </label>
            <select
              className={selectClass}
              value={imageTarget}
              onChange={(e) => setImageTarget(e.target.value)}
              disabled={imaging}
            >
              <option value="">{t("clone.pickDrive")}</option>
              {(drives ?? [])
                .filter((d) => !d.is_system && (d.kind === "fixed" || d.kind === "removable"))
                .map((d) => (
                  <option key={d.letter} value={d.letter}>
                    {driveOption(d, t)}
                  </option>
                ))}
            </select>
          </div>
          <Button onClick={createImage} disabled={!imageTarget || imaging}>
            {imaging ? (
              <RefreshCw size={14} className="animate-spin" />
            ) : (
              <ImageDown size={14} />
            )}
            {imaging ? t("clone.imaging") : t("clone.imageButton")}
          </Button>
          <p className="w-full text-[11px] text-slate-400 dark:text-slate-500">
            {t("clone.imageHint")}
          </p>
        </div>

        {/* Extend partition */}
        <div className="flex flex-wrap items-end gap-2 rounded-lg border border-slate-100 p-3 dark:border-slate-800">
          <div className="min-w-52 flex-1">
            <label className="mb-1 block text-xs text-slate-500 dark:text-slate-400">
              {t("clone.extendLabel")}
            </label>
            <select
              className={selectClass}
              value={extendLetter}
              onChange={(e) => setExtendLetter(e.target.value)}
              disabled={extending}
            >
              <option value="">{t("clone.pickDrive")}</option>
              {(drives ?? [])
                .filter((d) => d.kind === "fixed")
                .map((d) => (
                  <option key={d.letter} value={d.letter}>
                    {driveOption(d, t)}
                  </option>
                ))}
            </select>
          </div>
          <Button onClick={extend} disabled={!extendLetter || extending} variant="subtle">
            {extending ? <RefreshCw size={14} className="animate-spin" /> : <Expand size={14} />}
            {t("clone.extendButton")}
          </Button>
          <p className="w-full text-[11px] text-slate-400 dark:text-slate-500">
            {t("clone.extendHint")}
          </p>
        </div>

        <p className="text-[11px] leading-4 text-slate-400 dark:text-slate-500">
          {t("clone.bootableNote")}
        </p>
      </Card>
    </div>
  );
}
