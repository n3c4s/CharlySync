import { CloudDownload, CloudUpload } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useStore } from "../store";
import { formatBytes } from "../lib/format";

function formatEta(seconds: number): string {
  if (!isFinite(seconds) || seconds < 0) return "…";
  if (seconds < 60) return `${Math.ceil(seconds)}s`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes}m ${Math.ceil(seconds % 60)}s`;
  const hours = Math.floor(minutes / 60);
  return `${hours}h ${minutes % 60}m`;
}

/** Slim strip under the header showing live transfer progress. */
export function SyncProgressBar() {
  const { t } = useTranslation();
  const { progress, progressSpeed, folders } = useStore();

  if (!progress || progress.total_files === 0) return null;

  const pct =
    progress.total_bytes > 0
      ? Math.min(100, (progress.done_bytes / progress.total_bytes) * 100)
      : Math.min(100, (progress.done_files / progress.total_files) * 100);
  const folderLabel =
    folders.find((f) => f.id === progress.folder_id)?.label ?? progress.folder_id;
  const remaining = progress.total_bytes - progress.done_bytes;
  const eta = progressSpeed > 0 ? remaining / progressSpeed : null;
  const uploading = progress.phase === "upload";

  return (
    <div className="border-b border-slate-200 bg-spray/5 px-6 py-2 dark:border-slate-800 dark:bg-spray/10">
      <div className="mb-1.5 flex items-center gap-2 text-xs">
        {uploading ? (
          <CloudUpload size={14} className="shrink-0 text-spray dark:text-spray" />
        ) : (
          <CloudDownload size={14} className="shrink-0 text-spray dark:text-spray" />
        )}
        <span className="shrink-0 rounded bg-spray/15 px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide text-spray dark:bg-spray/100/20 dark:text-spray">
          {progress.transport}
        </span>
        <span className="font-medium text-slate-700 dark:text-slate-200">
          {uploading
            ? t("progress.uploading", { folder: folderLabel })
            : t("progress.downloading", { folder: folderLabel })}
        </span>
        <span className="min-w-0 flex-1 truncate text-slate-500 dark:text-slate-400">
          {progress.current_file}
        </span>
        <span className="shrink-0 tabular-nums text-slate-500 dark:text-slate-400">
          {t("progress.files", {
            done: progress.done_files,
            total: progress.total_files,
          })}
          {" · "}
          {formatBytes(progress.done_bytes)} / {formatBytes(progress.total_bytes)}
          {progressSpeed > 0 && <> · {formatBytes(progressSpeed)}/s</>}
          {eta !== null && <> · {t("progress.eta", { eta: formatEta(eta) })}</>}
        </span>
      </div>
      <div className="h-1.5 overflow-hidden rounded-full bg-slate-200 dark:bg-slate-800">
        <div
          className="h-full rounded-full bg-spray/100 transition-[width] duration-300 ease-linear dark:bg-spray"
          style={{ width: `${pct}%` }}
        />
      </div>
    </div>
  );
}
