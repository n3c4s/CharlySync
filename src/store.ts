import { create } from "zustand";
import {
  isPermissionGranted,
  requestPermission,
  sendNotification,
} from "@tauri-apps/plugin-notification";
import { api } from "./lib/api";
import i18n from "./i18n";
import type {
  DeviceInfo,
  EngineEvent,
  FolderStatus,
  PeerConfig,
  S3Config,
  SyncProgress,
} from "./lib/types";

export interface LogLine {
  level: string;
  message: string;
  ts: number;
}

export interface SyncHistoryEntry {
  ts: number;
  downloaded: number;
  deleted: number;
  conflicts: number;
}

interface AppState {
  ready: boolean;
  coreVersion: string;
  device: DeviceInfo | null;
  folders: FolderStatus[];
  peers: PeerConfig[];
  s3Config: S3Config | null;
  p2pOnline: boolean;
  s3Online: boolean;
  syncing: boolean;
  lastSyncAt: number | null;
  /// Live transfer progress (null when idle). speed is bytes/second.
  progress: SyncProgress | null;
  progressSpeed: number;
  /// Cumulative bytes moved since the app started.
  sessionUploaded: number;
  sessionDownloaded: number;
  logs: LogLine[];
  syncHistory: SyncHistoryEntry[];
  notificationsEnabled: boolean;

  init: () => Promise<void>;
  refreshDevice: () => Promise<void>;
  refreshFolders: () => Promise<void>;
  refreshPeers: () => Promise<void>;
  refreshTransports: () => Promise<void>;
  refreshAll: () => Promise<void>;
  syncNow: () => Promise<void>;
  pushLog: (level: string, message: string) => void;
}

let unlisten: (() => void) | null = null;
let pollTimer: ReturnType<typeof setInterval> | null = null;
let speedSamples: { ts: number; bytes: number }[] = [];

const MAX_SYNC_HISTORY = 20;

export const useStore = create<AppState>((set, get) => ({
  ready: false,
  coreVersion: "",
  device: null,
  folders: [],
  peers: [],
  s3Config: null,
  p2pOnline: false,
  s3Online: false,
  syncing: false,
  lastSyncAt: null,
  progress: null,
  progressSpeed: 0,
  sessionUploaded: 0,
  sessionDownloaded: 0,
  logs: [],
  syncHistory: [],
  notificationsEnabled: false,

  init: async () => {
    const coreVersion = await api.coreVersion().catch(() => "");
    set({ coreVersion });
    await get().refreshAll();
    set({ ready: true });

    ensureNotificationPermission().then((granted) =>
      set({ notificationsEnabled: granted }),
    );

    if (!unlisten) {
      unlisten = await api.onEngineEvent((event) => handleEvent(event, set, get));
    }
    // Light polling keeps transport status fresh even without events.
    if (!pollTimer) {
      pollTimer = setInterval(() => {
        get().refreshTransports();
      }, 5000);
    }
  },

  refreshDevice: async () => set({ device: await api.deviceInfo() }),
  refreshFolders: async () => set({ folders: await api.folderStatuses() }),
  refreshPeers: async () => set({ peers: await api.listPeers() }),
  refreshTransports: async () => {
    const [p2pOnline, s3Online, s3Config] = await Promise.all([
      api.p2pStatus().catch(() => false),
      api.s3Status().catch(() => false),
      api.getS3Config().catch(() => null),
    ]);
    set((s) => ({
      p2pOnline,
      s3Online,
      // Keep the previous object when nothing changed so views bound to
      // s3Config (the Settings form) don't reset while the user is typing.
      s3Config:
        JSON.stringify(s.s3Config) === JSON.stringify(s3Config)
          ? s.s3Config
          : s3Config,
    }));
  },
  refreshAll: async () => {
    await Promise.all([
      get().refreshDevice(),
      get().refreshFolders(),
      get().refreshPeers(),
      get().refreshTransports(),
    ]);
  },

  syncNow: async () => {
    set({ syncing: true });
    try {
      await api.syncNow();
      set({ lastSyncAt: Date.now() });
      await get().refreshFolders();
    } finally {
      set({ syncing: false });
    }
  },

  pushLog: (level, message) =>
    set((s) => ({
      logs: [{ level, message, ts: Date.now() }, ...s.logs].slice(0, 200),
    })),
}));

async function ensureNotificationPermission(): Promise<boolean> {
  try {
    if (await isPermissionGranted()) return true;
    const permission = await requestPermission();
    return permission === "granted";
  } catch {
    return false;
  }
}

function notify(title: string, body: string) {
  const { notificationsEnabled } = useStore.getState();
  // Skip native toasts while the window is focused; the in-app toast already
  // covers that case and a duplicate notification would just be noisy.
  if (!notificationsEnabled || document.hasFocus()) return;
  try {
    sendNotification({ title, body });
  } catch {
    // Notifications are best-effort; ignore failures (e.g. unsupported OS).
  }
}

function handleEvent(
  event: EngineEvent,
  set: (partial: Partial<AppState>) => void,
  get: () => AppState,
) {
  switch (event.type) {
    case "folderStats": {
      const folders = get().folders.map((f) =>
        f.id === event.folder_id ? { ...f, stats: event.stats } : f,
      );
      set({ folders });
      break;
    }
    case "folderScanned": {
      const s = event.summary;
      if (s.added || s.modified || s.deleted) {
        get().pushLog(
          "info",
          i18n.t("store.folderUpdated", {
            added: s.added,
            modified: s.modified,
            deleted: s.deleted,
          }),
        );
        get().refreshFolders();
      }
      break;
    }
    case "syncProgress": {
      const { type: _type, ...progress } = event;
      // New transfer batch (folder/phase changed or counters restarted):
      // drop stale speed samples.
      const prev = get().progress;
      const newStream =
        !prev ||
        prev.folder_id !== progress.folder_id ||
        prev.phase !== progress.phase ||
        progress.done_bytes < prev.done_bytes;
      // Accumulate session totals from the byte deltas of each stream.
      const delta = Math.max(
        0,
        progress.done_bytes - (newStream ? 0 : prev.done_bytes),
      );
      if (delta > 0) {
        if (progress.phase === "upload") {
          set({ sessionUploaded: get().sessionUploaded + delta });
        } else {
          set({ sessionDownloaded: get().sessionDownloaded + delta });
        }
      }
      const done =
        progress.done_files >= progress.total_files &&
        progress.done_bytes >= progress.total_bytes;
      if (done) {
        speedSamples = [];
        set({ progress: null, progressSpeed: 0 });
        break;
      }
      if (newStream) {
        speedSamples = [];
      }
      const now = Date.now();
      speedSamples.push({ ts: now, bytes: progress.done_bytes });
      // Speed over a sliding 10s window.
      speedSamples = speedSamples.filter((s) => now - s.ts <= 10_000);
      let speed = 0;
      if (speedSamples.length >= 2) {
        const first = speedSamples[0];
        const dt = (now - first.ts) / 1000;
        if (dt > 0.3) speed = (progress.done_bytes - first.bytes) / dt;
      }
      set({ progress, progressSpeed: speed });
      break;
    }
    case "peerSynced": {
      // The batch is over; clear any lingering progress bar.
      speedSamples = [];
      set({ progress: null, progressSpeed: 0 });
      const s = event.stats;
      get().pushLog(
        "info",
        i18n.t("store.syncedVia", {
          via: event.peer === "s3" ? "S3" : "P2P",
          downloaded: s.downloaded,
          deleted: s.deleted,
          conflicts: s.conflicts,
        }),
      );
      set({
        lastSyncAt: Date.now(),
        syncHistory: [
          ...get().syncHistory,
          {
            ts: Date.now(),
            downloaded: s.downloaded,
            deleted: s.deleted,
            conflicts: s.conflicts,
          },
        ].slice(-MAX_SYNC_HISTORY),
      });
      if (s.conflicts > 0) {
        const folder = get().folders.find((f) => f.id === event.folder_id);
        notify(
          i18n.t("store.notifyConflictTitle"),
          i18n.t("store.notifyConflictBody", {
            count: s.conflicts,
            folder: folder?.label ?? event.folder_id,
          }),
        );
      }
      break;
    }
    case "log": {
      get().pushLog(event.level, event.message);
      if (event.level === "error") {
        notify(i18n.t("store.notifyErrorTitle"), event.message);
      }
      break;
    }
  }
}
