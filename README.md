<div align="center">

# Blackpixel Sync

**P2P + S3 file synchronization for Windows and macOS**

*[Leer en español](README.es.md)*

Keep your folders identical across all your computers, automatically, without depending on
third-party services like Dropbox.

[![CI](https://github.com/n3c4s/CharlySync/actions/workflows/ci.yml/badge.svg)](https://github.com/n3c4s/CharlySync/actions/workflows/ci.yml)
[![Release](https://github.com/n3c4s/CharlySync/actions/workflows/release.yml/badge.svg)](https://github.com/n3c4s/CharlySync/actions/workflows/release.yml)
[![Web](https://img.shields.io/badge/web-blackpixel.one-6366f1)](https://blackpixel.one)
[![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20macOS-0078D6)](#)
[![License](https://img.shields.io/badge/license-MIT-green)](#license)

[blackpixel.one](https://blackpixel.one)

</div>

---

## What is it?

Blackpixel Sync is a desktop app that syncs folders between your computers **automatically and
continuously**. It's built for people who work across several machines (a home desktop plus one
or more laptops, on Windows and/or macOS) and want to keep the same data everywhere without
paying for a subscription or handing their files over to someone else's cloud.

- **Direct P2P** between your devices via [iroh](https://www.iroh.computer/) (QUIC with NAT
  traversal and public relays): when two machines are online at the same time, files travel
  directly between them.
- **Optional S3 relay** for when your machines **aren't online at the same time**: an S3 bucket
  (or S3-compatible service: Cloudflare R2, MinIO…) acts as an "always available" peer.
- **Syncthing-style conflict resolution**: data is never silently lost. If two devices edit the
  same file at the same time, a `*.sync-conflict-*` copy is kept.
- **Your keys, your trust**: every device has an ed25519 identity and devices are grouped into a
  "cluster" sharing a secret. QUIC connections are mutually authenticated.

## Download

The latest installable build is published automatically to
**[Releases](https://github.com/n3c4s/CharlySync/releases)** whenever a version is tagged (see
[CI/CD](#cicd-with-github-actions)):

- **Windows**: `Blackpixel Sync_x.y.z_x64-setup.exe` — no admin rights required, installs for
  your user only.
- **macOS (Apple Silicon)**: `Blackpixel Sync_x.y.z_aarch64.dmg` — open it and drag the app into
  `Applications`.

> **A note on unsigned builds:** this is an independent/open-source project without a paid code
> signing certificate, so the OS will warn you the first time you run it.
>
> - **Windows SmartScreen**: click **More info** → **Run anyway**.
> - **macOS Gatekeeper**: right-click the app → **Open** → **Open** again in the dialog (or run
>   `xattr -cr "/Applications/Blackpixel Sync.app"` in Terminal). This is standard for any app
>   distributed outside the App Store without an Apple Developer certificate.

## Features

- **Bilingual UI (Spanish/English)**, with automatic detection of your system language and a
  manual switcher (this also localizes the tray/menu-bar menu).
- **Light and dark mode**, switchable from the sidebar.
- Real-time bidirectional sync (filesystem watcher with debounce).
- Local SQLite index with **BLAKE3** hashing → content-based deduplication.
- Per-file **version vectors** to detect concurrent edits.
- Deletions propagate via *tombstones* (deleted files don't "come back to life").
- **Pause/resume sync** for each folder individually.
- **Drag and drop** a folder from the file explorer/Finder to add it.
- Search/filter in the folder and device lists, toast notifications, and confirmation dialogs
  before deleting folders or devices.
- **Native OS notifications** on sync conflicts or errors.
- OS integration: **tray/menu-bar icon**, closing the window keeps it running in the background,
  and optional **launch at login**.
- S3 credentials stored in your **OS credential manager** (Windows Credential Manager / macOS
  Keychain), never in plain text.
- Modern UI (React + Tailwind) with a status dashboard, folder/device management, conflict
  resolution, and a recent-activity mini chart.

## Architecture

```mermaid
flowchart TB
  subgraph PC_A [Desktop]
    uiA[React UI] --> coreA[charly-core Rust]
    coreA --> dbA[(SQLite index)]
    coreA --> watchA[notify watcher]
    watchA --> folderA[Synced folder]
  end
  subgraph PC_B [Laptop]
    uiB[React UI] --> coreB[charly-core Rust]
    coreB --> dbB[(SQLite index)]
  end
  coreA <-->|"iroh QUIC"| coreB
  coreA <-->|relay when offline| s3[(S3 bucket)]
  coreB <-->|relay when offline| s3
  coreA -.->|discovery/relay| relays[Public iroh relays]
  coreB -.->|discovery/relay| relays
```

| Component | Technology |
|---|---|
| Backend / engine | Rust |
| Desktop shell | [Tauri 2](https://tauri.app/) |
| UI | React + TypeScript + Vite + Tailwind CSS + react-i18next |
| P2P transport | iroh (QUIC, relays, discovery) |
| Backup storage | S3 / S3-compatible via `object_store` |
| Index | SQLite (`rusqlite`) + BLAKE3 hashing |

### Repository layout

```
.
├── crates/charly-core/   # Pure sync engine (no Tauri), testable on its own
│   └── src/
│       ├── identity.rs        # Device key (ed25519) + cluster secret
│       ├── index.rs           # Folder scanning + SQLite index + BLAKE3
│       ├── watcher.rs         # Real-time changes (notify)
│       ├── versioning.rs      # Per-file version vectors
│       ├── transport_p2p.rs   # Sync protocol over iroh/QUIC
│       ├── transport_s3.rs    # S3 backend (object_store)
│       ├── sync_engine.rs     # Sync decision logic and conflicts
│       └── engine.rs          # Orchestrator
├── src-tauri/            # Tauri app (commands + events to the UI, tray, notifications)
│   ├── tauri.conf.json        # Shared config
│   ├── tauri.windows.conf.json # Windows-only overrides (NSIS installer)
│   └── tauri.macos.conf.json   # macOS-only overrides (.app / .dmg)
├── src/                  # React frontend
│   └── i18n/                  # ES/EN dictionaries (react-i18next)
└── .github/workflows/    # CI (build/check) and Release (Windows + macOS installers)
```

> The internal name of the Rust *crates* (`charly-core`) and of the P2P protocol stays stable for
> compatibility; the user-facing product is **Blackpixel Sync**.

## Requirements to build from source

- [Rust](https://rustup.rs/) (stable)
- [Node.js](https://nodejs.org/) LTS
- **Windows**: Microsoft C++ Build Tools (needed to compile Rust on Windows); WebView2 is
  preinstalled on Windows 10/11.
- **macOS**: Xcode Command Line Tools (`xcode-select --install`).

## Development

```bash
# Install frontend dependencies
npm install

# Run the app in development mode (hot-reload for UI + backend)
npm run tauri dev
```

## Building the installer locally

```bash
npm run tauri build
```

This produces, depending on your OS:

```
# Windows
src-tauri/target/release/bundle/nsis/Blackpixel Sync_<version>_x64-setup.exe

# macOS
src-tauri/target/release/bundle/dmg/Blackpixel Sync_<version>_aarch64.dmg
src-tauri/target/release/bundle/macos/Blackpixel Sync.app
```

## CI/CD with GitHub Actions

The repository includes two workflows under [.github/workflows](.github/workflows):

- **[`ci.yml`](.github/workflows/ci.yml)**: on every push/PR to `main`, builds the frontend
  (`npm run build`) and checks the Rust workspace (`cargo check --workspace`) on both
  **Windows** and **macOS** runners. Fast, doesn't produce installers.
- **[`release.yml`](.github/workflows/release.yml)**: when a `vX.Y.Z` tag is pushed (or the
  workflow is run manually from the *Actions* tab), it builds the full installers with
  [`tauri-apps/tauri-action`](https://github.com/tauri-apps/tauri-action) on a
  Windows + macOS (Apple Silicon) matrix, and publishes both as a draft **Release** on GitHub,
  ready to review and publish.

To cut a new version:

```bash
git tag v0.2.0
git push origin v0.2.0
```

## Usage (pairing two computers)

1. Open Blackpixel Sync on the **first computer** → **Devices** → *Create cluster*. Copy the
   cluster code.
2. On the **second computer** → **Devices** → *Join a cluster* and paste the code.
3. Exchange the **Node ID** of both machines (copy button) and add them as *peers*.
4. In **Folders**, add a folder on the first machine (or drag it in from the file
   explorer/Finder); on the second, link it using the same **folder ID**.
5. (Optional) In **Settings**, configure an **S3** bucket as a relay for when your machines
   aren't online at the same time, and enable **launch at login**.

## Privacy and security

- P2P connections are encrypted and mutually authenticated via each device's ed25519 keys
  (QUIC/TLS).
- The S3 *secret access key* is stored in your OS credential manager.
- There are no proprietary intermediary servers: discovery and relaying use iroh's public
  infrastructure; content always travels encrypted.

## License

MIT. Made with care by [Blackpixel](https://blackpixel.one).
