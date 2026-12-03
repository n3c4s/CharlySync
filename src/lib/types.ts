// Mirrors the serde-serialized types exposed by the Rust core.

export interface DeviceInfo {
  name: string;
  node_id: string;
  has_cluster: boolean;
  cluster_code: string | null;
}

export interface FolderStats {
  file_count: number;
  total_bytes: number;
}

export interface FolderConfig {
  id: string;
  label: string;
  path: string;
  enabled: boolean;
  encrypted: boolean;
  on_demand: boolean;
  // Connection ids this folder syncs to; null = all connections.
  remotes: string[] | null;
  // Honor .gitignore + skip node_modules.
  dev_mode: boolean;
  // Skip disguise (d3) regenerable files (history, caches, temp, logs).
  disguise_mode: boolean;
  // Custom exclusion globs.
  exclude: string[];
  // Only these subfolders sync (empty = whole folder).
  include: string[];
  // Uploads only; deletions never propagate either way.
  backup_mode: boolean;
}

// FolderStatus flattens FolderConfig and adds stats.
export interface FolderStatus extends FolderConfig {
  stats: FolderStats;
  last_synced_ms: number | null;
}

export interface PeerConfig {
  node_id: string;
  label: string;
}

/// Someone we let into a few folders, as opposed to a device of our own.
export interface GuestConfig {
  token: string;
  label: string;
  folders: string[];
  node_id: string | null;
  writable: boolean;
}

/// Someone who let us into a few of theirs.
export interface HostConfig {
  node_id: string;
  label: string;
  token: string;
}

export type StorageProvider = "s3" | "gcs" | "azure" | "webdav";

export interface S3Config {
  provider: StorageProvider;
  bucket: string;
  region: string;
  endpoint: string | null;
  prefix: string;
  access_key_id: string;
  enabled: boolean;
}

export interface S3File {
  name: string;
  key: string;
  size: number;
  modified_ms: number;
}

export interface S3Listing {
  path: string;
  dirs: string[];
  files: S3File[];
}

// One adoptable folder from a connection's workspace manifest.
export interface WorkspaceFolder {
  id: string;
  label: string;
  encrypted: boolean;
  dev_mode: boolean;
  disguise_mode: boolean;
}

// An adoptable folder plus the peer or connection offering it.
export interface DiscoveredFolder extends WorkspaceFolder {
  source: string;
}

// One application declared in the workspace (winget/brew installable).
export interface WorkspaceApp {
  name: string;
  winget_id: string;
  brew_id: string;
}

// A workspace app plus whether it's installed here (null = unknown).
export interface AppStatus extends WorkspaceApp {
  installed: boolean | null;
}

// A configured storage connection plus live status.
export interface RemoteStatus {
  id: string;
  name: string;
  storage: S3Config;
  interval_secs: number;
  connected: boolean;
}

export interface SyncStats {
  downloaded: number;
  deleted: number;
  conflicts: number;
  local_wins: number;
}

export interface ReconcileSummary {
  added: number;
  modified: number;
  deleted: number;
  unchanged: number;
}

export interface ConflictEntry {
  conflict_rel: string;
  original_rel: string;
}

export interface SyncProgress {
  transport: string;
  folder_id: string;
  phase: "upload" | "download";
  current_file: string;
  done_files: number;
  total_files: number;
  done_bytes: number;
  total_bytes: number;
}

// Tagged union emitted on the "engine-event" channel.
export type EngineEvent =
  | { type: "folderScanned"; folder_id: string; summary: ReconcileSummary }
  | { type: "folderStats"; folder_id: string; stats: FolderStats }
  | { type: "peerSynced"; peer: string; folder_id: string; stats: SyncStats }
  | { type: "log"; level: string; message: string }
  | ({ type: "syncProgress" } & SyncProgress);

// ---- Disk clone (Windows) ----------------------------------------------------

export interface DriveInfo {
  letter: string;
  label: string;
  fs: string;
  total: number;
  free: number;
  kind: "fixed" | "removable" | "network" | "cdrom" | "other";
  is_system: boolean;
}

export interface PhysicalDisk {
  number: number;
  name: string;
  size: number;
  partition_style: string;
  is_boot: boolean;
  is_system: boolean;
  bus: string;
}

export interface CloneProgress {
  phase: "" | "idle" | "scanning" | "copying" | "done" | "error" | "cancelled";
  files_total: number;
  files_done: number;
  files_skipped: number;
  bytes_total: number;
  bytes_done: number;
  verified: number;
  verify_failed: number;
  current: string;
  errors: string[];
  error_count: number;
  source: string;
  dest: string;
}
