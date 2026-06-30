import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import type {
  ConflictEntry,
  DeviceInfo,
  EngineEvent,
  FolderConfig,
  FolderStatus,
  PeerConfig,
  S3Config,
} from "./types";

export const api = {
  coreVersion: () => invoke<string>("core_version"),

  // Device & cluster
  deviceInfo: () => invoke<DeviceInfo>("device_info"),
  setDeviceName: (name: string) =>
    invoke<DeviceInfo>("set_device_name", { name }),
  createCluster: () => invoke<string>("create_cluster"),
  joinCluster: (code: string) => invoke<DeviceInfo>("join_cluster", { code }),

  // Folders
  folderStatuses: () => invoke<FolderStatus[]>("folder_statuses"),
  addFolder: (path: string, label: string) =>
    invoke<FolderConfig>("add_folder", { path, label }),
  addLinkedFolder: (id: string, path: string, label: string) =>
    invoke<FolderConfig>("add_linked_folder", { id, path, label }),
  removeFolder: (id: string) => invoke<void>("remove_folder", { id }),
  setFolderEnabled: (id: string, enabled: boolean) =>
    invoke<void>("set_folder_enabled", { id, enabled }),
  scanFolder: (id: string) => invoke("scan_folder", { id }),
  scanAll: () => invoke<void>("scan_all"),

  // Peers
  listPeers: () => invoke<PeerConfig[]>("list_peers"),
  addPeer: (nodeId: string, label: string) =>
    invoke<void>("add_peer", { nodeId, label }),
  removePeer: (nodeId: string) => invoke<void>("remove_peer", { nodeId }),

  // Transports
  p2pStatus: () => invoke<boolean>("p2p_status"),
  syncNow: () => invoke<void>("sync_now"),
  getS3Config: () => invoke<S3Config | null>("get_s3_config"),
  s3Status: () => invoke<boolean>("s3_status"),
  setS3Config: (config: S3Config, secretAccessKey: string) =>
    invoke<void>("set_s3_config", { config, secretAccessKey }),
  disableS3: () => invoke<void>("disable_s3"),

  // Conflicts
  listConflicts: (folderId: string) =>
    invoke<ConflictEntry[]>("list_conflicts", { folderId }),
  resolveConflict: (folderId: string, conflictRel: string, keepConflict: boolean) =>
    invoke<void>("resolve_conflict", { folderId, conflictRel, keepConflict }),

  // Windows integration
  autostartEnabled: () => invoke<boolean>("autostart_enabled"),
  setAutostart: (enabled: boolean) =>
    invoke<void>("set_autostart", { enabled }),
  setUiLanguage: (lang: string) => invoke<void>("set_ui_language", { lang }),

  // Pick a directory with the native dialog.
  pickDirectory: async (): Promise<string | null> => {
    const result = await open({ directory: true, multiple: false });
    return typeof result === "string" ? result : null;
  },

  // Subscribe to engine events.
  onEngineEvent: (handler: (event: EngineEvent) => void): Promise<UnlistenFn> =>
    listen<EngineEvent>("engine-event", (e) => handler(e.payload)),
};
