import { create } from "zustand";

export type ToastType = "success" | "error" | "info";

export interface ToastItem {
  id: number;
  type: ToastType;
  message: string;
}

interface ToastState {
  toasts: ToastItem[];
  pushToast: (type: ToastType, message: string) => void;
  dismissToast: (id: number) => void;
}

let nextId = 1;
const TOAST_TTL_MS = 4500;

export const useToastStore = create<ToastState>((set) => ({
  toasts: [],
  pushToast: (type, message) => {
    const id = nextId++;
    set((s) => ({ toasts: [...s.toasts, { id, type, message }] }));
    setTimeout(() => {
      set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) }));
    }, TOAST_TTL_MS);
  },
  dismissToast: (id) =>
    set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),
}));

export const toast = {
  success: (message: string) => useToastStore.getState().pushToast("success", message),
  error: (message: string) => useToastStore.getState().pushToast("error", message),
  info: (message: string) => useToastStore.getState().pushToast("info", message),
};
