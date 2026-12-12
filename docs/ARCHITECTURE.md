# Crab Space — Architecture & Engineering Decisions

## 1. Ecosystem Alignment: Audit of CrabPDF (CRABPDF)

Before designing Crab Space, the sibling repository `CRABPDF` (`v0.8.7`) was inspected (read-only). The following architectural and visual principles were carried over without coupling the two repositories:

- **Toolchain & Safety**: Rust Edition 2024, `rust-version = "1.95"`, Cargo workspace `resolver = "3"`, `unsafe_code = "forbid"`, and `clippy::all = "warn"` with `-D warnings` in CI.
- **Native GUI Stack**: `eframe` with `glow` (OpenGL) backend and `default_fonts` for low RAM overhead, fast startup, and broad compatibility with older GPUs.
- **Zero-Bloat Vector Iconography**: Custom monochromatic icons rendered via `egui::Painter` in normalized `[0.0, 1.0]` coordinates — crisp at any DPI with no icon-font dependency.
- **Integrated Window Chrome**: Frameless custom titlebar on Windows/Linux (`with_decorations(cfg!(target_os = "macos"))`), full-size content view on macOS, caption controls with subtle hover transitions, and clean collapsible sidebar.
- **Motion & Polish**: Short, interruptible transitions (~160 ms), zero continuous repainting when idle.
- **Release Optimization**: `opt-level = 3`, `lto = "thin"`, `strip = true`.
- **Decoupled Core**: Domain logic, scanning, persistence, statistics, and cleanup live in pure-Rust crates completely independent of `egui`.

## 2. Workspace Architecture

```text
craft-space/
├── Cargo.toml
├── crates/
│   ├── craft-core/       # Pure domain models, mutually exclusive file classifier, config (TOML), errors
│   ├── craft-platform/   # OS volume enumeration (sysinfo), installed apps (Winreg / Linux / macOS), disk allocation helpers
│   ├── craft-scanner/    # ScanBackend trait, PortableScanner, cancel/pause, dev artifact detector, 5-phase BLAKE3 duplicates, notify watcher
│   ├── craft-storage/    # Embedded SQLite (WAL, versioned migrations, normalized schema, batched writes)
│   ├── craft-history/    # Snapshot recording, retention/compaction, snapshot-to-snapshot diffing
│   ├── craft-stats/      # Pure-Rust statistics: growth rates, mean/median/stddev, 7d/30d SMA, linear regression, anomalies, depletion projection
│   ├── craft-cleanup/    # Safe 10-step cleanup pipeline, risk tiers, protected-path guards, re-validation, Trash default
│   ├── craft-ui/         # Design tokens, Light/Dark themes, painter icons, Squarified Treemap, virtualized Tree View, all 9 views
│   └── craft-app/        # Native binary entrypoint, background worker threads, bounded channels, eframe runtime
├── benchmarks/           # Release-mode scanner & treemap benchmarks
├── tests/                # End-to-end integration tests over temporary filesystem fixtures
├── docs/                 # Architecture & engineering documentation
└── .github/workflows/    # Cross-platform CI (Windows, Ubuntu, macOS)
```

## 3. Core Engineering Guarantees

1. **Data Safety First**:
   - Never runs elevated by default.
   - Cleanup follows a strict 10-step pipeline: Detect → Classify → Present Evidence → Select → Preview → Confirm → Re-validate (path, identity, symlink check) → Execute (Trash by default; permanent delete off by default) → Log (`cleanup_events`) → Refresh.
   - Protected paths (OS roots, `.git`, SSH/GPG keys, personal documents, app configs) are blocked from automatic selection.
   - Duplicate groups never auto-select all copies.
2. **Measurement Accuracy**:
   - Mutually exclusive storage categories (`StorageCategory`) prevent double-counting.
   - Tracks both logical size and physical allocated size where determinable.
   - Tracks `unaccounted_bytes = os_used_bytes - scanned_bytes` explicitly rather than hiding discrepancies.
   - Hard links are deduplicated by file identity where available; symlinks are never followed into cycles.
   - Never fabricates historical data prior to installation or unverified SMART/hardware metrics.
3. **Performance & Responsiveness**:
   - UI thread never touches the filesystem or SQLite directly; all work runs on background threads communicating over bounded `crossbeam_channel` queues.
   - Startup loads the last persisted snapshot immediately from SQLite while refreshing volume info asynchronously.
   - Large folder lists are virtualized (`egui::ScrollArea::show_rows`).
   - Treemap uses a pure-Rust Squarified Treemap algorithm with bounded depth/node budget.
   - No continuous repainting when idle (`ctx.request_repaint()` only while scanning or animating).
4. **Local-First & Private**:
   - Zero network calls, zero telemetry, zero accounts.
   - History and database can be purged completely from Settings.
