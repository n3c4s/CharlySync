import { CheckCircle2, XCircle, Info, X } from "lucide-react";
import { useToastStore, type ToastType } from "../lib/toast";

/** Title-bar treatment per severity, in the house error-dialog language. */
const bars: Record<ToastType, string> = {
  success: "bg-term text-ink",
  error: "bg-spray text-white",
  info: "bg-fg text-bg",
};

const codes: Record<ToastType, string> = {
  success: "OK_200",
  error: "ERR_500",
  info: "LOG_001",
};

const icons: Record<ToastType, typeof CheckCircle2> = {
  success: CheckCircle2,
  error: XCircle,
  info: Info,
};

export function ToastContainer() {
  const { toasts, dismissToast } = useToastStore();

  if (toasts.length === 0) return null;

  return (
    <div className="pointer-events-none fixed bottom-5 right-5 z-50 flex w-80 flex-col gap-2.5">
      {toasts.map((t) => {
        const Icon = icons[t.type];
        return (
          <div
            key={t.id}
            className="animate-toast-in pointer-events-auto border-2 border-line bg-surface shadow-hard"
          >
            <div
              className={`flex items-center justify-between gap-2 px-2 py-1 ${bars[t.type]}`}
            >
              <span className="flex items-center gap-1.5 font-mono text-[9px] uppercase tracking-[0.18em]">
                <Icon size={11} />
                {codes[t.type]}
              </span>
              <button
                onClick={() => dismissToast(t.id)}
                className="shrink-0"
                aria-label="dismiss"
              >
                <X size={12} />
              </button>
            </div>
            <p className="px-3 py-2.5 font-mono text-[11px] leading-relaxed text-fg">
              {t.message}
            </p>
          </div>
        );
      })}
    </div>
  );
}
