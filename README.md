# CrabSpace — Native Storage Intelligence

**Understand your storage.**

CrabSpace is a native, local-first desktop storage intelligence application written in Rust. Part of the same native desktop ecosystem as CrabPDF, it is designed for speed, low memory usage, measurement accuracy, safe junk cleanup, and historical insight into how your disks evolve over time.

## Key Capabilities

- **Overview**: At-a-glance storage capacity, mutually exclusive segmented category bar with interactive **Category Inspector** (click *Other*, *Applications*, etc. to see what lives inside and get cleanup recommendations), **Storage Temperature** folder heatmap, smooth **File Size** and **File Age** area curves, live **System RAM & CrabSpace footprint**, historical usage curve, top file types, and one-click low-risk cleanup recommendations.
- **Disks**: Automatic volume detection with capacity, filesystem, mount point, stable identifier, physical/logical distinction when available, and targeted volume or folder scanning.
- **Explorer**: Virtualized hierarchical Tree View with clickable sort headers, `Up` navigation, proportional bars, and interactive **Squarified Treemap** with drill-down breadcrumbs.
- **History & Statistics**: Embedded SQLite snapshots (WAL mode, compact depth-bounded cache), snapshot-to-snapshot diffs, moving averages (7d/30d), linear regression, anomaly detection, and caveat-aware storage depletion projections.
- **Applications**: OS-aware installed application discovery distinguishing installer-declared vs. scanner-measured sizes, with official OS uninstaller delegation.
- **Development**: Detects 12+ language ecosystems — Rust (`target`), JS/TS (`node_modules`, `dist`, `.next`, `.astro`), Python (`.venv`, `__pycache__`), Go (`vendor`), C#/.NET (`bin`, `obj`), Java/Maven (`target`), Gradle/Android, Flutter/Dart, PHP/Composer, Ruby, Swift, CMake, Unity/Unreal, global caches, and Docker (via official CLI) — grouped by project with source-vs-artifact breakdown.
- **Duplicates**: Virtualized 5-phase exact duplicate detector (size grouping -> singleton elimination -> partial hash -> full BLAKE3 hash -> byte verification) with hard-link awareness and safe `Select All (Keep Oldest)` guard.
- **Cleanup**: Virtualized 10-step safe cleanup workflow with hierarchical candidate deduplication, risk/category/path filters, batched system Trash execution (`trash::delete_all`) with live progress & cancellation, protected-path guards, and audit log.

## Architecture

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for architectural and engineering decisions.

## Building, Testing & Packaging

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release
```

Run directly from the workspace root:

```bash
cargo run --release
```

Build a portable Windows release ZIP (`dist/crabspace-0.1.0-windows-x64.zip` + SHA-256):

```powershell
.\scripts\package-windows.ps1
```
