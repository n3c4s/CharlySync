import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open, save } from "@tauri-apps/plugin-dialog";
import type {
  AppStatus,
  CloneProgress,
  ConflictEntry,
  DeviceInfo,
  DiscoveredFolder,
  DriveInfo,
  EngineEvent,
  PhysicalDisk,
  FolderConfig,
  FolderStatus,
  GuestConfig,
  HostConfig,
  PeerConfig,
  RemoteStatus,
  S3Config,
  S3File,
  S3Listing,
  WorkspaceApp,
} from "./types";

export const api = {
  coreVersion: () => invoke<string>("core_version"),

  // Device & cluster
  deviceInfo: () => invoke<DeviceInfo>("device_info"),
  setDeviceName: (name: string) =>
    invoke<DeviceInfo>("set_device_name", { name }),
  createCluster: () => invoke<string>("create_cluster"),
  joinCluster: (code: string) => invoke<DeviceInfo>("join_cluster", { code }),
  inviteCode: () => invoke<string>("invite_code"),
  joinInvite: (code: string) => invoke<DeviceInfo>("join_invite", { code }),

  // Folders
  folderStatuses: () => invoke<FolderStatus[]>("folder_statuses"),
  addFolder: (path: string, label: string) =>
    invoke<FolderConfig>("add_folder", { path, label }),
  addLinkedFolder: (id: string, path: string, label: string) =>
    invoke<FolderConfig>("add_linked_folder", { id, path, label }),
  removeFolder: (id: string) => invoke<void>("remove_folder", { id }),
  setFolderEnabled: (id: string, enabled: boolean) =>
    invoke<void>("set_folder_enabled", { id, enabled }),
  setFolderRemotes: (id: string, remotes: string[] | null) =>
    invoke<void>("set_folder_remotes", { id, remotes }),
  setFolderFilters: (id: string, devMode: boolean, disguiseMode: boolean) =>
    invoke<void>("set_folder_filters", { id, devMode, disguiseMode }),
  setFolderRules: (
    id: string,
    exclude: string[],
    include: string[],
    backupMode: boolean,
  ) => invoke<void>("set_folder_rules", { id, exclude, include, backupMode }),
  getMachineProfile: () => invoke<string>("get_machine_profile"),
  setMachineProfile: (profile: string) =>
    invoke<void>("set_machine_profile", { profile }),
  leaveComputer: (deleteFiles: boolean) =>
    invoke<void>("leave_computer", { deleteFiles }),
  listApps: () => invoke<AppStatus[]>("list_apps"),
  detectInstalledApps: () =>
    invoke<WorkspaceApp[]>("detect_installed_apps"),
  installApp: (name: string) => invoke<void>("install_app", { name }),
  setWorkspaceApps: (apps: WorkspaceApp[]) =>
    invoke<void>("set_workspace_apps", { apps }),
  fetchWorkspace: (remote: string | null) =>
    invoke<DiscoveredFolder[]>("fetch_workspace", { remote }),
  adoptWorkspace: (remote: string | null, basePath: string, folderIds: string[]) =>
    invoke<number>("adopt_workspace", { remote, basePath, folderIds }),
  scanFolder: (id: string) => invoke("scan_folder", { id }),
  scanAll: () => invoke<void>("scan_all"),

  // Peers
  listPeers: () => invoke<PeerConfig[]>("list_peers"),
  addPeer: (nodeId: string, label: string) =>
    invoke<void>("add_peer", { nodeId, label }),
  removePeer: (nodeId: string) => invoke<void>("remove_peer", { nodeId }),

  // Guests
  createGuestInvite: (label: string, folders: string[], writable: boolean) =>
    invoke<string>("create_guest_invite", { label, folders, writable }),
  joinGuestInvite: (code: string) =>
    invoke<string>("join_guest_invite", { code }),
  listGuests: () => invoke<GuestConfig[]>("list_guests"),
  listHosts: () => invoke<HostConfig[]>("list_hosts"),
  revokeGuest: (token: string) => invoke<void>("revoke_guest", { token }),
  setGuestFolders: (token: string, folders: string[]) =>
    invoke<void>("set_guest_folders", { token, folders }),
  leaveHost: (nodeId: string) => invoke<void>("leave_host", { nodeId }),

  // Transports
  p2pStatus: () => invoke<boolean>("p2p_status"),
  syncNow: () => invoke<void>("sync_now"),
  s3Status: () => invoke<boolean>("s3_status"),

  // Storage connections
  listRemotes: () => invoke<RemoteStatus[]>("list_remotes"),
  addRemote: (
    name: string,
    config: S3Config,
    secret: string,
    intervalSecs: number,
  ) => invoke<void>("add_remote", { name, config, secret, intervalSecs }),
  exportInvite: (remoteId: string, dest: string) =>
    invoke<void>("export_invite", { remoteId, dest }),
  importInvite: (path: string) => invoke<string>("import_invite", { path }),
  connectRemote: (id: string) => invoke<void>("connect_remote", { id }),
  disconnectRemote: (id: string) => invoke<void>("disconnect_remote", { id }),
  removeRemote: (id: string) => invoke<void>("remove_remote", { id }),
  setRemoteInterval: (id: string, secs: number) =>
    invoke<void>("set_remote_interval", { id, secs }),

  // Explorer (remote = connection id, or null for the first online one)
  s3Browse: (remote: string | null, path: string) =>
    invoke<S3Listing>("s3_browse", { remote, path }),
  s3Download: (remote: string | null, key: string, dest: string) =>
    invoke<void>("s3_download", { remote, key, dest }),
  s3Upload: (remote: string | null, dest: string, sources: string[]) =>
    invoke<void>("s3_upload", { remote, dest, sources }),
  s3Delete: (remote: string | null, path: string, isDir: boolean) =>
    invoke<void>("s3_delete", { remote, path, isDir }),
  s3Rename: (remote: string | null, path: string, newName: string, isDir: boolean) =>
    invoke<void>("s3_rename", { remote, path, newName, isDir }),
  s3ListVersions: (remote: string | null, path: string) =>
    invoke<S3File[]>("s3_list_versions", { remote, path }),
  s3ListTrash: (remote: string | null, dir: string) =>
    invoke<S3File[]>("s3_list_trash", { remote, dir }),
  s3Restore: (remote: string | null, path: string, versionKey: string) =>
    invoke<void>("s3_restore", { remote, path, versionKey }),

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

  // Disk clone & migration (Windows)
  listDrives: () => invoke<DriveInfo[]>("list_drives"),
  listPhysicalDisks: () => invoke<PhysicalDisk[]>("list_physical_disks"),
  startDiskClone: (source: string, dest: string, verify: boolean) =>
    invoke<void>("start_disk_clone", { source, dest, verify }),
  cancelDiskClone: () => invoke<void>("cancel_disk_clone"),
  cloneProgress: () => invoke<CloneProgress>("clone_progress"),
  createSystemImage: (target: string) =>
    invoke<string>("create_system_image", { target }),
  extendPartition: (letter: string) =>
    invoke<string>("extend_partition", { letter }),
  onCloneEvent: (handler: (event: CloneProgress) => void): Promise<UnlistenFn> =>
    listen<CloneProgress>("clone-event", (e) => handler(e.payload)),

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

  // Pick an .unsupported invitation to import.
  pickInvite: async (): Promise<string | null> => {
    const result = await open({
      multiple: false,
      filters: [{ name: "UNSUPPORTED_", extensions: ["unsupported"] }],
    });
    return typeof result === "string" ? result : null;
  },

  // Subscribe to engine events.
  onEngineEvent: (handler: (event: EngineEvent) => void): Promise<UnlistenFn> =>
    listen<EngineEvent>("engine-event", (e) => handler(e.payload)),
};
