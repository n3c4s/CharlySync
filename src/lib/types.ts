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
}

// FolderStatus flattens FolderConfig and adds stats.
export interface FolderStatus extends FolderConfig {
  stats: FolderStats;
}

export interface PeerConfig {
  node_id: string;
  label: string;
}

export interface S3Config {
  bucket: string;
  region: string;
  endpoint: string | null;
  prefix: string;
  access_key_id: string;
  enabled: boolean;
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

// Tagged union emitted on the "engine-event" channel.
export type EngineEvent =
  | { type: "folderScanned"; folder_id: string; summary: ReconcileSummary }
  | { type: "folderStats"; folder_id: string; stats: FolderStats }
  | { type: "peerSynced"; peer: string; folder_id: string; stats: SyncStats }
  | { type: "log"; level: string; message: string };
