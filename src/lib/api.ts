import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open, save } from "@tauri-apps/plugin-dialog";
import type {
  ConflictEntry,
  DeviceInfo,
  EngineEvent,
  FolderConfig,
  FolderStatus,
  PeerConfig,
  S3Config,
  S3File,
  S3Listing,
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
  s3Browse: (path: string) => invoke<S3Listing>("s3_browse", { path }),
  s3Download: (key: string, dest: string) =>
    invoke<void>("s3_download", { key, dest }),
  s3Upload: (dest: string, sources: string[]) =>
    invoke<void>("s3_upload", { dest, sources }),
  s3Delete: (path: string, isDir: boolean) =>
    invoke<void>("s3_delete", { path, isDir }),
  s3Rename: (path: string, newName: string, isDir: boolean) =>
    invoke<void>("s3_rename", { path, newName, isDir }),
  s3ListVersions: (path: string) =>
    invoke<S3File[]>("s3_list_versions", { path }),
  s3ListTrash: (dir: string) => invoke<S3File[]>("s3_list_trash", { dir }),
  s3Restore: (path: string, versionKey: string) =>
    invoke<void>("s3_restore", { path, versionKey }),

  getSyncInterval: () => invoke<number>("get_sync_interval"),
  setSyncInterval: (secs: number) =>
    invoke<void>("set_sync_interval", { secs }),

  // End-to-end encryption
  e2eStatus: () => invoke<boolean>("e2e_status"),
  setE2eKey: (passphrase: string) =>
    invoke<void>("set_e2e_key", { passphrase }),
  setFolderEncrypted: (id: string, encrypted: boolean) =>
    invoke<void>("set_folder_encrypted", { id, encrypted }),

  // Files on demand (Windows)
  createCloudFolder: (localPath: string) =>
    invoke<FolderConfig>("create_cloud_folder", { localPath }),
  freeSpace: (id: string) => invoke<number>("free_space", { id }),

  // Conflicts
  listConflicts: (folderId: string) =>
    invoke<ConflictEntry[]>("list_conflicts", { folderId }),
  resolveConflict: (folderId: string, conflictRel: string, keepConflict: boolean) =>
    invoke<void>("resolve_conflict", { folderId, conflictRel, keepConflict }),

  // OS integration
  autostartEnabled: () => invoke<boolean>("autostart_enabled"),
  setAutostart: (enabled: boolean) =>
    invoke<void>("set_autostart", { enabled }),
  setUiLanguage: (lang: string) => invoke<void>("set_ui_language", { lang }),

  // Pick a directory with the native dialog.
  pickDirectory: async (): Promise<string | null> => {
    const result = await open({ directory: true, multiple: false });
    return typeof result === "string" ? result : null;
  },

  // Pick where to save a downloaded file with the native dialog.
  pickSavePath: async (defaultName: string): Promise<string | null> => {
    const result = await save({ defaultPath: defaultName });
    return typeof result === "string" ? result : null;
  },

  // Pick one or more files to upload with the native dialog.
  pickFiles: async (): Promise<string[]> => {
    const result = await open({ multiple: true });
    if (Array.isArray(result)) return result;
    return typeof result === "string" ? [result] : [];
  },

  // Subscribe to engine events.
  onEngineEvent: (handler: (event: EngineEvent) => void): Promise<UnlistenFn> =>
    listen<EngineEvent>("engine-event", (e) => handler(e.payload)),
};
