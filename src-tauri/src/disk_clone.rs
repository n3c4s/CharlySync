//! Disk clone & migration.
//!
//! Two capabilities exposed to the UI:
//! - Data-disk cloning: a verified, resumable file-level copy from one drive
//!   (or folder) to another, with live progress events on `clone-event`.
//! - System-disk helpers: create a Windows system image (`wbadmin`) and
//!   extend a partition to fill a bigger disk, both via UAC elevation.
//!
//! A file-level copy intentionally does NOT produce a bootable Windows disk;
//! the UI explains that and routes the system drive through the wizard.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, State};

/// Event channel carrying `CloneProgress` snapshots to the UI.
const CLONE_EVENT: &str = "clone-event";

/// Root-level artifacts that must never travel to another disk: volume
/// metadata, memory/swap files and Windows servicing leftovers.
const ROOT_EXCLUDES: &[&str] = &[
    "$RECYCLE.BIN",
    "$Recycle.Bin",
    "System Volume Information",
    "pagefile.sys",
    "hiberfil.sys",
    "swapfile.sys",
    "DumpStack.log.tmp",
    "$WinREAgent",
];

/// How many individual error messages to keep verbatim (the count keeps
/// incrementing past this so the summary stays truthful).
const MAX_ERRORS: usize = 100;

#[derive(Clone, Serialize, Default)]
pub struct CloneProgress {
    /// idle | scanning | copying | done | error | cancelled
    pub phase: String,
    pub files_total: u64,
    pub files_done: u64,
    pub files_skipped: u64,
    pub bytes_total: u64,
    pub bytes_done: u64,
    pub verified: u64,
    pub verify_failed: u64,
    pub current: String,
    pub errors: Vec<String>,
    pub error_count: u64,
    pub source: String,
    pub dest: String,
}

/// Shared state of the (single) clone task.
#[derive(Default)]
pub struct CloneState {
    running: AtomicBool,
    cancel: AtomicBool,
    progress: Mutex<CloneProgress>,
}

pub type SharedCloneState = Arc<CloneState>;

/// A logical volume as shown in the drive pickers.
#[derive(Serialize)]
pub struct DriveInfo {
    pub letter: String,
    pub label: String,
    pub fs: String,
    pub total: u64,
    pub free: u64,
    /// fixed | removable | network | cdrom | other
    pub kind: String,
    pub is_system: bool,
}

/// A physical disk as shown in the system-disk wizard.
#[derive(Serialize)]
pub struct PhysicalDisk {
    pub number: u64,
    pub name: String,
    pub size: u64,
    pub partition_style: String,
    pub is_boot: bool,
    pub is_system: bool,
    pub bus: String,
}

/// Run PowerShell without flashing a console window.
#[cfg(windows)]
fn powershell(script: &str) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut cmd = std::process::Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", script]);
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    cmd
}

/// Run `script` and parse its stdout as JSON. `ConvertTo-Json` emits a bare
/// object (not an array) for single results; normalize to a Vec.
#[cfg(windows)]
fn powershell_json(script: &str) -> Result<Vec<serde_json::Value>, String> {
    let out = powershell(script).output().map_err(|e| e.to_string())?;
    let raw = String::from_utf8_lossy(&out.stdout);
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let value: serde_json::Value = serde_json::from_str(trimmed).map_err(|e| e.to_string())?;
    Ok(match value {
        serde_json::Value::Array(items) => items,
        single => vec![single],
    })
}

fn v_str(v: &serde_json::Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn v_u64(v: &serde_json::Value) -> u64 {
    v.as_u64().unwrap_or_else(|| {
        // WMI occasionally serializes 64-bit sizes as strings.
        v.as_str().and_then(|s| s.parse().ok()).unwrap_or(0)
    })
}

/// Logical drives with size, label and type, for the clone pickers.
#[tauri::command]
pub async fn list_drives() -> Result<Vec<DriveInfo>, String> {
    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(|| {
            let items = powershell_json(
                "Get-CimInstance Win32_LogicalDisk | Select-Object DeviceID,VolumeName,\
                 FileSystem,Size,FreeSpace,DriveType | ConvertTo-Json -Compress",
            )?;
            let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
            Ok(items
                .iter()
                .map(|d| {
                    let letter = v_str(&d["DeviceID"]);
                    DriveInfo {
                        is_system: letter.eq_ignore_ascii_case(&system),
                        label: v_str(&d["VolumeName"]),
                        fs: v_str(&d["FileSystem"]),
                        total: v_u64(&d["Size"]),
                        free: v_u64(&d["FreeSpace"]),
                        kind: match d["DriveType"].as_u64() {
                            Some(2) => "removable",
                            Some(3) => "fixed",
                            Some(4) => "network",
                            Some(5) => "cdrom",
                            _ => "other",
                        }
                        .into(),
                        letter,
                    }
                })
                .collect())
        })
        .await
        .map_err(|e| e.to_string())?
    }
    #[cfg(not(windows))]
    {
        Err("disk cloning is only available on Windows".into())
    }
}

/// Physical disks, so the wizard can show old vs. new hardware.
#[tauri::command]
pub async fn list_physical_disks() -> Result<Vec<PhysicalDisk>, String> {
    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(|| {
            let items = powershell_json(
                "Get-Disk | Select-Object Number,FriendlyName,Size,\
                 @{n='PartitionStyle';e={\"$($_.PartitionStyle)\"}},IsBoot,IsSystem,\
                 @{n='BusType';e={\"$($_.BusType)\"}} | ConvertTo-Json -Compress",
            )?;
            Ok(items
                .iter()
                .map(|d| PhysicalDisk {
                    number: v_u64(&d["Number"]),
                    name: v_str(&d["FriendlyName"]),
                    size: v_u64(&d["Size"]),
                    partition_style: v_str(&d["PartitionStyle"]),
                    is_boot: d["IsBoot"].as_bool().unwrap_or(false),
                    is_system: d["IsSystem"].as_bool().unwrap_or(false),
                    bus: v_str(&d["BusType"]),
                })
                .collect())
        })
        .await
        .map_err(|e| e.to_string())?
    }
    #[cfg(not(windows))]
    {
        Err("disk cloning is only available on Windows".into())
    }
}

/// Free bytes on the volume holding `path` (Windows), or None if unknown.
#[cfg(windows)]
fn volume_free_bytes(path: &Path) -> Option<u64> {
    let display = display_path(path);
    let letter = display.get(0..2).filter(|p| p.ends_with(':'))?;
    let items = powershell_json(&format!(
        "Get-CimInstance Win32_LogicalDisk -Filter \"DeviceID='{letter}'\" | \
         Select-Object FreeSpace | ConvertTo-Json -Compress"
    ))
    .ok()?;
    items.first().map(|d| v_u64(&d["FreeSpace"]))
}

#[cfg(not(windows))]
fn volume_free_bytes(_path: &Path) -> Option<u64> {
    None
}

/// Strip the `\\?\` extended-length prefix for human display.
fn display_path(path: &Path) -> String {
    let s = path.to_string_lossy();
    s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
}

impl CloneState {
    fn snapshot(&self) -> CloneProgress {
        self.progress.lock().expect("progress lock").clone()
    }

    fn update(&self, f: impl FnOnce(&mut CloneProgress)) {
        f(&mut self.progress.lock().expect("progress lock"));
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// Emit the current progress to the UI (throttling is the caller's job).
fn emit_progress(app: &AppHandle, state: &CloneState) {
    let _ = app.emit(CLONE_EVENT, state.snapshot());
}

/// Latest progress snapshot, so the view can restore state on remount.
#[tauri::command]
pub fn clone_progress(state: State<'_, SharedCloneState>) -> CloneProgress {
    state.snapshot()
}

/// Ask the running clone task to stop after the current file.
#[tauri::command]
pub fn cancel_disk_clone(state: State<'_, SharedCloneState>) {
    state.cancel.store(true, Ordering::Relaxed);
}

/// Start a verified file-level clone of `source` into `dest`.
///
/// Resumable: files already present at the destination with identical size
/// and modification time are skipped, so re-running after an interruption
/// only copies what's missing.
#[tauri::command]
pub fn start_disk_clone(
    app: AppHandle,
    state: State<'_, SharedCloneState>,
    source: String,
    dest: String,
    verify: bool,
) -> Result<(), String> {
    let state = state.inner().clone();
    if state.running.swap(true, Ordering::SeqCst) {
        return Err("Ya hay un clonado en curso. / A clone is already running.".into());
    }
    state.cancel.store(false, Ordering::Relaxed);

    // Validate & canonicalize up front so errors surface in the invoke result
    // instead of only inside the worker.
    let prepared = (|| -> Result<(PathBuf, PathBuf), String> {
        let src = std::fs::canonicalize(&source)
            .map_err(|e| format!("origen inaccesible '{source}': {e}"))?;
        std::fs::create_dir_all(&dest).map_err(|e| format!("no se pudo crear '{dest}': {e}"))?;
        let dst = std::fs::canonicalize(&dest)
            .map_err(|e| format!("destino inaccesible '{dest}': {e}"))?;
        if src == dst || dst.starts_with(&src) || src.starts_with(&dst) {
            return Err(
                "El origen y el destino se solapan; elige un destino en otro disco.".into(),
            );
        }
        Ok((src, dst))
    })();
    let (src, dst) = match prepared {
        Ok(pair) => pair,
        Err(e) => {
            state.running.store(false, Ordering::SeqCst);
            return Err(e);
        }
    };

    state.update(|p| {
        *p = CloneProgress {
            phase: "scanning".into(),
            source: display_path(&src),
            dest: display_path(&dst),
            ..Default::default()
        }
    });
    emit_progress(&app, &state);

    std::thread::spawn(move || {
        clone_worker(&app, &state, &src, &dst, verify);
        state.running.store(false, Ordering::SeqCst);
        emit_progress(&app, &state);
    });
    Ok(())
}

/// One file to copy, discovered during the scan phase.
struct WorkItem {
    src: PathBuf,
    dst: PathBuf,
    size: u64,
    /// Destination already has an identical copy (size + mtime) — skip.
    reuse: bool,
}

/// Whether `dst` already holds a copy of `src` (same size, mtime within 2s —
/// FAT stores timestamps at 2-second granularity).
fn same_file(src_meta: &std::fs::Metadata, dst: &Path) -> bool {
    let Ok(dst_meta) = std::fs::metadata(dst) else {
        return false;
    };
    if !dst_meta.is_file() || dst_meta.len() != src_meta.len() {
        return false;
    }
    match (src_meta.modified(), dst_meta.modified()) {
        (Ok(a), Ok(b)) => {
            let delta = if a > b {
                a.duration_since(b)
            } else {
                b.duration_since(a)
            };
            delta.map(|d| d.as_secs() <= 2).unwrap_or(false)
        }
        _ => false,
    }
}

fn push_error(state: &CloneState, msg: String) {
    state.update(|p| {
        p.error_count += 1;
        if p.errors.len() < MAX_ERRORS {
            p.errors.push(msg);
        }
    });
}

/// blake3 of a whole file, streamed.
fn hash_file(path: &Path) -> std::io::Result<blake3::Hash> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    std::io::copy(&mut file, &mut hasher)?;
    Ok(hasher.finalize())
}

fn clone_worker(app: &AppHandle, state: &CloneState, src: &Path, dst: &Path, verify: bool) {
    // ---- Phase 1: scan ------------------------------------------------------
    // Walk the source once to know totals (for real progress + a free-space
    // check) and which files the destination already has.
    let mut items: Vec<WorkItem> = Vec::new();
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut bytes_reusable: u64 = 0;
    let mut scanned: u64 = 0;

    let walker = walkdir::WalkDir::new(src).follow_links(false).into_iter();
    for entry in walker {
        if state.cancelled() {
            state.update(|p| p.phase = "cancelled".into());
            return;
        }
        let entry = match entry {
            Ok(e) => e,
            Err(e) => {
                push_error(state, format!("escaneo: {e}"));
                continue;
            }
        };
        let rel = match entry.path().strip_prefix(src) {
            Ok(r) if !r.as_os_str().is_empty() => r.to_path_buf(),
            _ => continue,
        };
        // Volume metadata / swap files at the root never travel.
        if rel.components().count() == 1 {
            let name = rel.to_string_lossy();
            if ROOT_EXCLUDES.iter().any(|x| name.eq_ignore_ascii_case(x)) {
                continue;
            }
        }
        // Symlinks and junctions are skipped: following them risks cycles and
        // duplicating data; recreating them cross-disk is rarely wanted.
        if entry.path_is_symlink() {
            state.update(|p| p.files_skipped += 1);
            continue;
        }
        let target = dst.join(&rel);
        if entry.file_type().is_dir() {
            dirs.push(target);
        } else if entry.file_type().is_file() {
            let meta = match entry.metadata() {
                Ok(m) => m,
                Err(e) => {
                    push_error(state, format!("{}: {e}", display_path(entry.path())));
                    continue;
                }
            };
            let reuse = same_file(&meta, &target);
            if reuse {
                bytes_reusable += meta.len();
            }
            items.push(WorkItem {
                src: entry.path().to_path_buf(),
                dst: target,
                size: meta.len(),
                reuse,
            });
            state.update(|p| {
                p.files_total += 1;
                p.bytes_total += meta.len();
            });
        }
        scanned += 1;
        if scanned % 2000 == 0 {
            emit_progress(app, state);
        }
    }

    // Fail early if the destination volume can't hold what's missing.
    let bytes_total = state.snapshot().bytes_total;
    let needed = bytes_total.saturating_sub(bytes_reusable);
    if let Some(free) = volume_free_bytes(dst) {
        if free < needed {
            state.update(|p| p.phase = "error".into());
            push_error(
                state,
                format!(
                    "Espacio insuficiente en destino: se necesitan {} y quedan {} libres.",
                    human_bytes(needed),
                    human_bytes(free)
                ),
            );
            return;
        }
    }

    // ---- Phase 2: copy (+ inline verify) ------------------------------------
    state.update(|p| p.phase = "copying".into());
    emit_progress(app, state);

    for dir in &dirs {
        if let Err(e) = std::fs::create_dir_all(dir) {
            push_error(state, format!("{}: {e}", display_path(dir)));
        }
    }

    let mut last_emit = std::time::Instant::now();
    for item in &items {
        if state.cancelled() {
            state.update(|p| p.phase = "cancelled".into());
            return;
        }
        state.update(|p| p.current = display_path(&item.src));

        if item.reuse {
            state.update(|p| {
                p.files_done += 1;
                p.files_skipped += 1;
                p.bytes_done += item.size;
            });
        } else {
            match copy_one(&item.src, &item.dst) {
                Ok(()) => {
                    if verify {
                        match (hash_file(&item.src), hash_file(&item.dst)) {
                            (Ok(a), Ok(b)) if a == b => state.update(|p| p.verified += 1),
                            (Ok(_), Ok(_)) => {
                                state.update(|p| p.verify_failed += 1);
                                push_error(
                                    state,
                                    format!(
                                        "verificación fallida: {}",
                                        display_path(&item.src)
                                    ),
                                );
                            }
                            (Err(e), _) | (_, Err(e)) => {
                                state.update(|p| p.verify_failed += 1);
                                push_error(
                                    state,
                                    format!("verificación: {}: {e}", display_path(&item.src)),
                                );
                            }
                        }
                    }
                    state.update(|p| {
                        p.files_done += 1;
                        p.bytes_done += item.size;
                    });
                }
                Err(e) => {
                    push_error(state, format!("{}: {e}", display_path(&item.src)));
                    state.update(|p| {
                        p.files_done += 1;
                        p.bytes_done += item.size;
                    });
                }
            }
        }

        if last_emit.elapsed().as_millis() >= 250 {
            emit_progress(app, state);
            last_emit = std::time::Instant::now();
        }
    }

    state.update(|p| {
        p.current = String::new();
        p.phase = if p.error_count > 0 { "error" } else { "done" }.into();
    });
}

/// Copy one file, clearing a read-only destination if a previous copy left
/// one behind, and preserving the source modification time.
fn copy_one(src: &Path, dst: &Path) -> std::io::Result<()> {
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if let Ok(meta) = std::fs::metadata(dst) {
        let mut perms = meta.permissions();
        if perms.readonly() {
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(false);
            let _ = std::fs::set_permissions(dst, perms);
        }
    }
    std::fs::copy(src, dst)?;
    // fs::copy preserves mtime on Windows (CopyFileEx) but not everywhere;
    // set it explicitly so skip-if-same works on every platform.
    if let Ok(modified) = std::fs::metadata(src).and_then(|m| m.modified()) {
        if let Ok(file) = std::fs::OpenOptions::new().write(true).open(dst) {
            let _ = file.set_modified(modified);
        }
    }
    Ok(())
}

fn human_bytes(bytes: u64) -> String {
    const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

// ---- Elevated system-disk helpers -------------------------------------------

/// Run `body` in an elevated PowerShell (UAC prompt). The elevated process
/// writes its output to a temp log this process reads back afterwards.
/// `visible` shows the elevated console (useful for long native tools that
/// print progress, like wbadmin).
#[cfg(windows)]
fn run_elevated(body: &str, visible: bool) -> Result<String, String> {
    use std::time::{SystemTime, UNIX_EPOCH};
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let dir = std::env::temp_dir();
    let script = dir.join(format!("blackpixel-elevated-{stamp}.ps1"));
    let log = dir.join(format!("blackpixel-elevated-{stamp}.log"));
    let log_str = log.to_string_lossy().replace('\'', "''");

    let content = format!(
        "$ErrorActionPreference = 'Continue'\n\
         try {{\n{body}\n}} catch {{ $_ | Out-File -FilePath '{log_str}' -Encoding utf8; exit 1 }}\n"
    );
    std::fs::write(&script, content).map_err(|e| e.to_string())?;

    let window = if visible { "" } else { "-WindowStyle Hidden " };
    let script_str = script.to_string_lossy().replace('\'', "''");
    let launcher = format!(
        "try {{ $p = Start-Process -FilePath 'powershell' -Verb RunAs -Wait -PassThru {window}\
         -ArgumentList @('-NoProfile','-ExecutionPolicy','Bypass','-File','{script_str}'); \
         exit $p.ExitCode }} catch {{ exit 125 }}"
    );
    let status = powershell(&launcher).status().map_err(|e| e.to_string())?;

    let output = std::fs::read_to_string(&log).unwrap_or_default();
    let _ = std::fs::remove_file(&script);
    let _ = std::fs::remove_file(&log);

    match status.code() {
        Some(0) => Ok(output),
        Some(125) => Err("Permiso de administrador denegado. / Administrator permission denied.".into()),
        code => {
            let tail: String = output
                .lines()
                .rev()
                .take(6)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join("\n");
            Err(format!("exit {:?}: {tail}", code.unwrap_or(-1)))
        }
    }
}

/// A single drive letter, validated (these strings are interpolated into
/// PowerShell, so anything else is rejected).
fn valid_letter(input: &str) -> Result<char, String> {
    let letter = input.trim().trim_end_matches(['\\', ':']);
    let mut chars = letter.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_alphabetic() => Ok(c.to_ascii_uppercase()),
        _ => Err(format!("unidad no válida: '{input}'")),
    }
}

/// Create a full Windows system image (EFI + system partitions) on `target`
/// using the built-in `wbadmin`. Slow — possibly hours; the elevated console
/// stays visible so the user can watch the native progress output.
#[tauri::command]
pub async fn create_system_image(target: String) -> Result<String, String> {
    #[cfg(windows)]
    {
        let letter = valid_letter(&target)?;
        tauri::async_runtime::spawn_blocking(move || {
            // Output stays on the visible elevated console (wbadmin prints
            // native progress there); only the exit code is captured.
            let body = format!(
                "wbadmin start backup -backupTarget:{letter}: -allCritical -quiet\n\
                 $code = $LASTEXITCODE\n\
                 \"wbadmin exit $code\" | Out-File -FilePath \
                 $PSCommandPath.Replace('.ps1', '.log') -Encoding utf8\n\
                 exit $code"
            );
            run_elevated(&body, true)
        })
        .await
        .map_err(|e| e.to_string())?
    }
    #[cfg(not(windows))]
    {
        let _ = target;
        Err("system images are only available on Windows".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_letter_accepts_common_forms() {
        assert_eq!(valid_letter("E").unwrap(), 'E');
        assert_eq!(valid_letter("e:").unwrap(), 'E');
        assert_eq!(valid_letter("E:\\").unwrap(), 'E');
        assert!(valid_letter("").is_err());
        assert!(valid_letter("EF:").is_err());
        assert!(valid_letter("E; rm -rf").is_err());
    }

    #[test]
    fn copy_preserves_mtime_and_same_file_detects_it() {
        let dir = std::env::temp_dir().join(format!("bp-clone-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("a.txt");
        let dst = dir.join("sub").join("a.txt");
        std::fs::write(&src, b"hello clone").unwrap();

        copy_one(&src, &dst).unwrap();
        assert_eq!(std::fs::read(&dst).unwrap(), b"hello clone");

        // Identical size + mtime → recognized as reusable (resume support).
        let meta = std::fs::metadata(&src).unwrap();
        assert!(same_file(&meta, &dst));

        // Changed content with different size → not reusable.
        std::fs::write(&src, b"hello clone changed").unwrap();
        let meta = std::fs::metadata(&src).unwrap();
        assert!(!same_file(&meta, &dst));

        // Re-copy over a read-only destination succeeds and matches again.
        let mut perms = std::fs::metadata(&dst).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&dst, perms).unwrap();
        copy_one(&src, &dst).unwrap();
        let meta = std::fs::metadata(&src).unwrap();
        assert!(same_file(&meta, &dst));
        assert_eq!(
            hash_file(&src).unwrap(),
            hash_file(&dst).unwrap(),
            "verification hashes must match after copy"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Extend the partition behind `letter` to fill its disk — the final step
/// after cloning onto a bigger drive.
#[tauri::command]
pub async fn extend_partition(letter: String) -> Result<String, String> {
    #[cfg(windows)]
    {
        let letter = valid_letter(&letter)?;
        tauri::async_runtime::spawn_blocking(move || {
            let body = format!(
                "$ErrorActionPreference = 'Stop'\n\
                 $max = (Get-PartitionSupportedSize -DriveLetter {letter}).SizeMax\n\
                 $cur = (Get-Partition -DriveLetter {letter}).Size\n\
                 if ($max - $cur -lt 10MB) {{ \
                 'ALREADY_MAX' | Out-File -FilePath $PSCommandPath.Replace('.ps1', '.log') -Encoding utf8; exit 0 }}\n\
                 Resize-Partition -DriveLetter {letter} -Size $max\n\
                 \"OK $max\" | Out-File -FilePath $PSCommandPath.Replace('.ps1', '.log') -Encoding utf8\n\
                 exit 0"
            );
            run_elevated(&body, false)
        })
        .await
        .map_err(|e| e.to_string())?
    }
    #[cfg(not(windows))]
    {
        let _ = letter;
        Err("partition resizing is only available on Windows".into())
    }
}
