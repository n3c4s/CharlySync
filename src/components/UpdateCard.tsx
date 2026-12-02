import { useState } from "react";
import { Download, RefreshCw, ShieldCheck } from "lucide-react";
import { useTranslation } from "react-i18next";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { Button, Card, SectionTitle } from "./ui";
import { toast } from "../lib/toast";
import { formatBytes } from "../lib/format";

type Phase =
  | { kind: "idle" }
  | { kind: "checking" }
  | { kind: "current" }
  | { kind: "found"; update: Update }
  | { kind: "downloading"; done: number; total: number }
  | { kind: "ready" };

export function UpdateCard({ currentVersion }: { currentVersion: string }) {
  const { t } = useTranslation();
  const [phase, setPhase] = useState<Phase>({ kind: "idle" });

  const look = async () => {
    setPhase({ kind: "checking" });
    try {
      const update = await check();
      setPhase(update ? { kind: "found", update } : { kind: "current" });
    } catch (e) {
      setPhase({ kind: "idle" });
      toast.error(String(e));
    }
  };

  const install = async (update: Update) => {
    // `total` only arrives with the first Started event, so the bar stays
    // indeterminate until then rather than claiming a fake denominator.
    let done = 0;
    let total = 0;
    setPhase({ kind: "downloading", done, total });
    try {
      await update.downloadAndInstall((event) => {
        if (event.event === "Started") {
          total = event.data.contentLength ?? 0;
        } else if (event.event === "Progress") {
          done += event.data.chunkLength;
        }
        setPhase({ kind: "downloading", done, total });
      });
      setPhase({ kind: "ready" });
    } catch (e) {
      setPhase({ kind: "found", update });
      toast.error(String(e));
    }
  };

  const busy = phase.kind === "checking" || phase.kind === "downloading";

  return (
    <div>
      <SectionTitle
        title={t("update.title")}
        subtitle={t("update.subtitle", { version: currentVersion || "…" })}
        action={
          phase.kind === "ready" ? (
            <Button onClick={() => relaunch()}>
              <RefreshCw size={12} />
              {t("update.restart")}
            </Button>
          ) : phase.kind === "found" ? (
            <Button onClick={() => install(phase.update)}>
              <Download size={12} />
              {t("update.install", { version: phase.update.version })}
            </Button>
          ) : (
            <Button variant="subtle" onClick={look} disabled={busy}>
              <RefreshCw size={12} className={busy ? "animate-spin" : ""} />
              {phase.kind === "checking" ? t("update.checking") : t("update.check")}
            </Button>
          )
        }
      />
      <Card className="px-4 py-3">
        {phase.kind === "downloading" ? (
          <>
            <p className="mb-2 font-mono text-[11px] text-fg-dim">
              {phase.total > 0
                ? `${formatBytes(phase.done)} / ${formatBytes(phase.total)}`
                : t("update.downloading")}
            </p>
            <div className="h-2 border-2 border-line">
              <div
                className="h-full bg-spray transition-[width] duration-200 ease-linear"
                style={{
                  width: phase.total > 0 ? `${(phase.done / phase.total) * 100}%` : "100%",
                }}
              />
            </div>
          </>
        ) : (
          <p className="flex items-center gap-2 font-mono text-[11px] text-fg-mute">
            {phase.kind === "current" && <ShieldCheck size={13} className="text-term" />}
            {phase.kind === "ready"
              ? t("update.readyHint")
              : phase.kind === "found"
                ? t("update.foundHint", { version: phase.update.version })
                : phase.kind === "current"
                  ? t("update.currentHint")
                  : t("update.idleHint")}
          </p>
        )}
      </Card>
    </div>
  );
}
