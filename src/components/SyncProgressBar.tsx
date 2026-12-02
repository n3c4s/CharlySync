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
    <div className="border-b-2 border-line bg-surface-2 px-5 py-2">
      <div className="mb-1.5 flex items-center gap-2 font-mono text-[10px] uppercase tracking-[0.12em]">
        {uploading ? (
          <CloudUpload size={13} className="shrink-0 text-spray" />
        ) : (
          <CloudDownload size={13} className="shrink-0 text-spray" />
        )}
        <span className="shrink-0 bg-spray px-1.5 py-0.5 text-white">
          {progress.transport}
        </span>
        <span className="shrink-0 text-fg">
          {uploading
            ? t("progress.uploading", { folder: folderLabel })
            : t("progress.downloading", { folder: folderLabel })}
        </span>
        <span className="min-w-0 flex-1 truncate normal-case tracking-normal text-fg-mute">
          {progress.current_file}
        </span>
        <span className="shrink-0 tabular-nums text-fg-dim">
          {t("progress.files", {
            done: progress.done_files,
            total: progress.total_files,
          })}
          {" · "}
          {formatBytes(progress.done_bytes)} / {formatBytes(progress.total_bytes)}
          {progressSpeed > 0 && <> · {formatBytes(progressSpeed)}/s</>}
          {eta !== null && <> · {t("progress.eta", { eta: formatEta(eta) })}</>}
        </span>
        <span className="shrink-0 tabular-nums text-spray">{pct.toFixed(0)}%</span>
      </div>
      {/* Stepped fill: a loading bar that remembers it is made of blocks. */}
      <div
        className="h-2 border-2 border-line"
        role="progressbar"
        aria-valuenow={Math.round(pct)}
        aria-valuemin={0}
        aria-valuemax={100}
      >
        <div
          className="h-full bg-spray transition-[width] duration-300 ease-linear"
          style={{
            width: `${pct}%`,
            backgroundImage:
              "repeating-linear-gradient(90deg, transparent 0 5px, rgb(0 0 0 / 0.28) 5px 7px)",
          }}
        />
      </div>
    </div>
  );
}
