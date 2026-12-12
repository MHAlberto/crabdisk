<div align="center">

<img src="assets/crabspace-logo.png" alt="CrabSpace Logo" width="112" />

# CrabSpace

**Native Storage Intelligence — Understand your storage. Reclaim what you don't need.**

[![CI](https://github.com/MHAlberto/crabdisk/actions/workflows/ci.yml/badge.svg)](https://github.com/MHAlberto/crabdisk/actions/workflows/ci.yml)
[![Release](https://github.com/MHAlberto/crabdisk/actions/workflows/release.yml/badge.svg)](https://github.com/MHAlberto/crabdisk/releases)
[![Website](https://github.com/MHAlberto/crabdisk/actions/workflows/pages.yml/badge.svg)](https://mhalberto.github.io/crabdisk/)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-2024%20Edition-orange.svg)](https://www.rust-lang.org/)

[Website](https://mhalberto.github.io/crabdisk/) · [Latest Release](https://github.com/MHAlberto/crabdisk/releases/latest) · [Architecture](docs/ARCHITECTURE.md) · [Contributing](CONTRIBUTING.md)

<br />

<img src="assets/crabspace-showcase.png" alt="CrabSpace Desktop Interface" width="100%" />

</div>

---

## About CrabSpace

**CrabSpace** is a native, local-first desktop storage intelligence application written completely in **Rust** (`egui` + `eframe` + embedded `SQLite`). Part of the same native desktop ecosystem as **CrabPDF**, it is built for near-instant startup, low RAM usage, measurement accuracy, historical insight, and safe junk cleanup — with **zero Electron, zero WebView, zero telemetry, and zero cloud dependencies**.

## Key Features

| Module | What it does |
| :--- | :--- |
| **Overview** | Mutually exclusive segmented storage bar, interactive **Category Inspector** (click *Other*, *Applications*, etc. to see what lives inside and get safe recommendations), **Storage Temperature** folder heatmap, smooth **File Size** and **File Age** area curves, live **System RAM & CrabSpace footprint**, and one-click Markdown report export. |
| **Disks** | Automatic volume detection via OS APIs (capacity, used, available, filesystem, mount point, stable ID) and targeted volume or custom folder scanning. |
| **Explorer** | Virtualized **Tree View** (60 FPS on tens of thousands of entries) with clickable sort headers and `Up` navigation, plus a pure-Rust **Squarified Treemap** with drill-down breadcrumbs. |
| **History & Stats** | Embedded SQLite snapshots (WAL mode, compact depth-bounded cache), snapshot-to-snapshot diffs, 7d/30d moving averages, OLS linear regression, anomaly spike detection, and caveat-aware capacity projections. |
| **Applications** | OS-aware installed application discovery (Windows Registry, Linux `dpkg`, macOS `.app` bundles), distinguishing installer-declared vs. scanner-measured sizes, with official OS uninstaller delegation. |
| **Development** | Detects **12+ ecosystems** — Rust (`target`), JS/TS (`node_modules`, `dist`, `.next`, `.astro`), Python (`.venv`, `__pycache__`), Go (`vendor`), C#/.NET (`bin`, `obj`), Java/Maven, Gradle/Android, Flutter/Dart, PHP/Composer, Ruby, Swift, CMake, Unity/Unreal, global caches, and Docker CLI usage. |
| **Duplicates** | Virtualized 5-phase exact duplicate detector (`size -> singleton filter -> partial hash -> full BLAKE3 -> byte verification`) with hard-link awareness and `Select All (Keep Oldest)` guard. |
| **Safe Cleanup** | Virtualized 10-step cleanup pipeline with hierarchical deduplication, risk/category/path filters, batched system Trash execution (`trash::delete_all`) with live progress & cancel, protected-path guards, quick `Open Recycle Bin`, and audit log. |

## Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Ctrl+1` .. `Ctrl+9` | Switch between views (`Overview` through `Settings`) |
| `Ctrl+B` | Toggle left sidebar |
| `F5` / `Ctrl+R` | Scan selected volume |
| `Esc` | Close Category Inspector or Cleanup Preview |

## Installation & Quick Start

### Download Prebuilt Binary
Grab the latest release for **Windows**, **Linux**, or **macOS** from [GitHub Releases](https://github.com/MHAlberto/crabdisk/releases/latest) (includes `SHA256SUMS.txt`).

### Build from Source
Requires stable Rust (`1.95+`):

```bash
git clone https://github.com/MHAlberto/crabdisk.git
cd crabdisk
cargo run --release
```

### Verify & Package
```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release
```

On Windows, create a portable ZIP bundle (`dist/crabspace-0.1.0-windows-x64.zip` + `.sha256`):
```powershell
.\scripts\package-windows.ps1
```

## Workspace Architecture

CrabSpace is organized as a modular 9-crate Cargo workspace with `unsafe_code = "forbid"` workspace-wide (see [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)):

```text
crates/
├── craft-core/       # Domain models, zero-allocation file classifier, TOML config
├── craft-platform/   # OS volumes, live RAM telemetry, installed apps, Docker CLI
├── craft-scanner/    # ScanBackend, PortableScanner, 12+ lang dev detector, BLAKE3 duplicates
├── craft-storage/    # Embedded SQLite (WAL), versioned migrations, compact startup cache
├── craft-history/    # Snapshot windows & snapshot-to-snapshot diffs
├── craft-stats/      # Pure-Rust statistics (moving averages, regression, anomalies, projections)
├── craft-cleanup/    # Safe 10-step cleanup pipeline, Trash batching, protected-path guards
├── craft-ui/         # Flat design tokens, Painter charts, Squarified Treemap, 9 views
└── craft-app/        # Native binary (crabspace.exe), decoupled workers, eframe runtime
```

## Contributors

Thanks to everyone helping build CrabSpace! See [CONTRIBUTING.md](CONTRIBUTING.md) if you'd like to get involved.

<a href="https://github.com/MHAlberto/crabdisk/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=MHAlberto/crabdisk" alt="Contributors" />
</a>

- **[@MHAlberto](https://github.com/MHAlberto)** — Creator & Maintainer

## License

Released under the [MIT License](LICENSE).
