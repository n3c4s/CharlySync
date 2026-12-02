import { create } from "zustand";
import { useTranslation } from "react-i18next";
import { AlertTriangle } from "lucide-react";
import { Button, WindowCard } from "../components/ui";

export interface ConfirmOptions {
  title: string;
  message?: string;
  confirmLabel?: string;
  cancelLabel?: string;
  danger?: boolean;
}

interface PendingConfirm extends ConfirmOptions {
  resolve: (value: boolean) => void;
}

interface ConfirmState {
  pending: PendingConfirm | null;
  request: (options: ConfirmOptions) => Promise<boolean>;
  settle: (value: boolean) => void;
}

export const useConfirmStore = create<ConfirmState>((set, get) => ({
  pending: null,
  request: (options) =>
    new Promise<boolean>((resolve) => {
      set({ pending: { ...options, resolve } });
    }),
  settle: (value) => {
    const { pending } = get();
    if (pending) {
      pending.resolve(value);
      set({ pending: null });
    }
  },
}));

export function confirmAction(options: ConfirmOptions): Promise<boolean> {
  return useConfirmStore.getState().request(options);
}

export function ConfirmDialogHost() {
  const { pending, settle } = useConfirmStore();
  const { t } = useTranslation();

  if (!pending) return null;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-ink/70 p-4">
      <WindowCard
        code={pending.danger ? "ERR_0xDEAD" : "ASK_0x01"}
        title={pending.danger ? "destructive.exe" : "confirm.exe"}
        tone={pending.danger ? "spray" : "ink"}
        onClose={() => settle(false)}
        className="w-full max-w-sm shadow-hard"
      >
        <div className="flex items-start gap-3 p-5">
          {pending.danger && (
            <AlertTriangle size={20} className="mt-0.5 shrink-0 text-spray" />
          )}
          <div className="min-w-0">
            <h3 className="xp-cond text-[18px] text-fg">{pending.title}</h3>
            {pending.message && (
              <p className="mt-2 font-mono text-[11px] leading-relaxed text-fg-mute">
                {pending.message}
              </p>
            )}
          </div>
        </div>
        <div className="flex justify-end gap-2 border-t-2 border-line-soft px-5 py-3">
          <Button variant="ghost" onClick={() => settle(false)}>
            {pending.cancelLabel ?? t("common.cancel")}
          </Button>
          <Button
            variant={pending.danger ? "danger" : "primary"}
            onClick={() => settle(true)}
          >
            {pending.confirmLabel ?? t("common.confirm")}
          </Button>
        </div>
      </WindowCard>
    </div>
  );
}
