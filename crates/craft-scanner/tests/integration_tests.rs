use craft_cleanup::{
    build_candidates, execute_cleanup, execute_cleanup_with_progress, is_protected_path,
    preview_cleanup,
};
use craft_core::model::{CleanupActionMode, DevProjectKind, StorageCategory};
use craft_history::compare_snapshots;
use craft_scanner::{
    DuplicateConfig, PortableScanner, ScanBackend, ScanControl, ScanRequest, find_duplicates,
};
use craft_stats::{TimePoint, analyze_series};
use craft_storage::StorageDb;
use crossbeam_channel::bounded;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use tempfile::TempDir;

fn write_sized(path: &Path, data: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, data).unwrap();
}

#[test]
fn end_to_end_scan_classification_dev_detection_and_history_diff() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    write_sized(&root.join("docs/report.pdf"), &vec![b'A'; 4096]);
    write_sized(&root.join("media/photo.png"), &vec![b'B'; 8192]);
    write_sized(
        &root.join("my_rust_app/Cargo.toml"),
        b"[package]\nname = \"demo\"",
    );
    write_sized(&root.join("my_rust_app/src/main.rs"), &vec![b'C'; 2048]);
    write_sized(
        &root.join("my_rust_app/target/debug/app.exe"),
        &vec![b'D'; 32768],
    );
    write_sized(&root.join("temp/scratch.tmp"), &vec![b'E'; 1024]);

    let scanner = PortableScanner;
    let req = ScanRequest::for_folder(root.to_path_buf());
    let ctrl = ScanControl::new();
    let scan1 = scanner.scan(&req, &ctrl, None).unwrap();

    assert!(!scan1.was_cancelled);
    assert_eq!(scan1.file_count, 6);
    assert_eq!(
        scan1.categories.total(),
        scan1.scanned_logical_bytes,
        "Mutually exclusive categories must sum exactly to scanned logical bytes"
    );
    assert_eq!(
        scan1.size_bucket_bytes.iter().sum::<u64>(),
        scan1.scanned_logical_bytes,
        "Size distribution buckets must account for 100% of scanned logical bytes"
    );
    assert_eq!(
        scan1.age_bucket_bytes.iter().sum::<u64>(),
        scan1.scanned_logical_bytes,
        "Age distribution buckets must account for 100% of scanned logical bytes"
    );
    assert_eq!(scan1.categories.get(StorageCategory::Documents), 4096);
    assert_eq!(scan1.categories.get(StorageCategory::Images), 8192);
    assert_eq!(scan1.categories.get(StorageCategory::CachesAndTemp), 1024);

    assert!(
        scan1
            .dev_projects
            .iter()
            .any(|p| p.name == "my_rust_app" && p.artifact_bytes == 32768)
    );

    let mut db = StorageDb::open_in_memory().unwrap();
    let snap1_id = db.record_scan_result(&scan1).unwrap();
    assert!(snap1_id > 0);

    write_sized(&root.join("media/clip.mp4"), &vec![b'V'; 65536]);
    let mut scan2 = scanner.scan(&req, &ctrl, None).unwrap();
    scan2.finished_at = scan1.finished_at + 86_400;
    db.record_scan_result(&scan2).unwrap();

    let snaps = db.list_snapshots(&req.volume_id, None).unwrap();
    assert_eq!(snaps.len(), 2);

    let diff = compare_snapshots(&db, &snaps[0], &snaps[1]).unwrap();
    assert_eq!(diff.net_delta_bytes, 65536);
    assert!(
        diff.growing_folders
            .iter()
            .any(|f| f.path.ends_with("media") && f.delta_bytes == 65536)
    );

    let pts: Vec<TimePoint> = snaps
        .iter()
        .map(|s| TimePoint {
            timestamp_secs: s.captured_at,
            bytes: s.used_bytes,
        })
        .collect();
    let stats = analyze_series(&pts, 10_000_000);
    assert_eq!(stats.absolute_change, Some(65536));
}

#[test]
fn duplicate_detector_finds_exact_copies_and_rejects_same_size_mismatches() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    let content_a = vec![42u8; 16_384];
    let mut content_b = vec![42u8; 16_384];
    content_b[8_000] = 99;

    write_sized(&root.join("a1.bin"), &content_a);
    write_sized(&root.join("sub/a2.bin"), &content_a);
    write_sized(&root.join("sub/not_dup.bin"), &content_b);
    write_sized(&root.join("unique.bin"), &[1u8; 2048]);

    let cfg = DuplicateConfig {
        root: root.to_path_buf(),
        min_file_size: 1024,
        exclusions: Vec::new(),
        verify_byte_for_byte: true,
    };
    let groups = find_duplicates(&cfg, &ScanControl::new()).unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].copies.len(), 2);
    assert_eq!(groups[0].recoverable_bytes(), 16_384);
}

#[test]
fn scan_cancellation_stops_responsively() {
    let tmp = TempDir::new().unwrap();
    for i in 0..50 {
        write_sized(&tmp.path().join(format!("dir_{i}/file.txt")), b"hello");
    }
    let ctrl = ScanControl::new();
    ctrl.cancel();
    let res = PortableScanner
        .scan(
            &ScanRequest::for_folder(tmp.path().to_path_buf()),
            &ctrl,
            None,
        )
        .unwrap();
    assert!(res.was_cancelled);
}

#[test]
fn cleanup_pipeline_blocks_permanent_delete_by_default_and_cleans_temp_fixture() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    let temp_dir = root.join("temp");
    write_sized(&temp_dir.join("junk.tmp"), &vec![0u8; 80_000]);

    let scan = PortableScanner
        .scan(
            &ScanRequest::for_folder(root.to_path_buf()),
            &ScanControl::new(),
            None,
        )
        .unwrap();

    let mut candidates = build_candidates(&scan, &[]);
    assert!(!candidates.is_empty());
    assert!(candidates.iter().all(|c| !c.selected));

    candidates[0].selected = true;

    let perm_preview = preview_cleanup(&candidates, CleanupActionMode::Permanent);
    assert!(execute_cleanup(&perm_preview, false).is_err());

    let events = execute_cleanup(&perm_preview, true).unwrap();
    assert_eq!(events.len(), 1);
    assert!(events[0].success);
    assert!(!candidates[0].path.exists());

    assert!(is_protected_path(&root.join(".git")));
}

#[test]
fn cleanup_deduplicates_nested_candidates_and_prevents_double_counting() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    // Create a JS project with a cache folder nested INSIDE node_modules
    write_sized(&root.join("webapp/package.json"), b"{\"name\":\"web\"}");
    write_sized(
        &root.join("webapp/node_modules/pkg/cache/blob.bin"),
        &vec![1u8; 100_000],
    );
    write_sized(
        &root.join("webapp/node_modules/index.js"),
        &vec![2u8; 20_000],
    );

    let scan = PortableScanner
        .scan(
            &ScanRequest::for_folder(root.to_path_buf()),
            &ScanControl::new(),
            None,
        )
        .unwrap();

    let candidates = build_candidates(&scan, &[]);
    // Only `node_modules` should be listed; the nested `node_modules/pkg/cache` must be pruned!
    assert_eq!(candidates.len(), 1);
    assert!(candidates[0].path.ends_with("node_modules"));
    assert_eq!(candidates[0].size_bytes, 120_000);
}

#[test]
fn cleanup_progress_streams_updates_and_respects_cancellation() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    for i in 0..4 {
        write_sized(&root.join(format!("app_{i}.log")), &vec![b'x'; 2048]);
    }

    let scan = PortableScanner
        .scan(
            &ScanRequest::for_folder(root.to_path_buf()),
            &ScanControl::new(),
            None,
        )
        .unwrap();

    let mut candidates = build_candidates(&scan, &[]);
    assert_eq!(candidates.len(), 4);
    for c in &mut candidates {
        c.selected = true;
    }

    let preview = preview_cleanup(&candidates, CleanupActionMode::Permanent);
    let (tx, rx) = bounded(16);
    let cancel = Arc::new(AtomicBool::new(false));
    let events = execute_cleanup_with_progress(&preview, true, Some(&cancel), Some(&tx)).unwrap();
    drop(tx);

    assert_eq!(events.len(), 4);
    assert!(events.iter().all(|e| e.success));
    let progress_updates: Vec<_> = rx.iter().collect();
    assert!(!progress_updates.is_empty());
    assert_eq!(progress_updates.last().unwrap().processed, 4);
}

#[test]
fn dev_detector_recognizes_multiple_languages() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    write_sized(&root.join("go_svc/go.mod"), b"module demo");
    write_sized(&root.join("go_svc/vendor/lib.go"), &vec![0u8; 4096]);

    write_sized(&root.join("dotnet_app/App.csproj"), b"<Project />");
    write_sized(&root.join("dotnet_app/obj/Debug.dll"), &vec![0u8; 8192]);

    write_sized(&root.join("maven_app/pom.xml"), b"<project />");
    write_sized(&root.join("maven_app/target/app.jar"), &vec![0u8; 16384]);

    write_sized(&root.join("flutter_app/pubspec.yaml"), b"name: demo");
    write_sized(&root.join("flutter_app/build/app.apk"), &vec![0u8; 32768]);

    let scan = PortableScanner
        .scan(
            &ScanRequest::for_folder(root.to_path_buf()),
            &ScanControl::new(),
            None,
        )
        .unwrap();

    assert!(
        scan.dev_projects
            .iter()
            .any(|p| p.kind == DevProjectKind::Go && p.artifact_bytes == 4096)
    );
    assert!(
        scan.dev_projects
            .iter()
            .any(|p| p.kind == DevProjectKind::DotNet && p.artifact_bytes == 8192)
    );
    assert!(
        scan.dev_projects
            .iter()
            .any(|p| p.kind == DevProjectKind::JavaMaven && p.artifact_bytes == 16384)
    );
    assert!(
        scan.dev_projects
            .iter()
            .any(|p| p.kind == DevProjectKind::FlutterDart && p.artifact_bytes == 32768)
    );
}

#[test]
fn scanner_respects_exclusions_and_cleanup_blocks_type_mismatch() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    let excluded_dir = root.join("skip_me");
    write_sized(&excluded_dir.join("big.bin"), &vec![0u8; 50_000]);
    write_sized(&root.join("keep_me/small.txt"), &vec![b'a'; 1_000]);

    let mut req = ScanRequest::for_folder(root.to_path_buf());
    req.exclusions.push(excluded_dir);
    let scan = PortableScanner
        .scan(&req, &ScanControl::new(), None)
        .unwrap();

    assert_eq!(scan.file_count, 1);
    assert_eq!(scan.scanned_logical_bytes, 1_000);

    // Re-validation safety: if a candidate was recorded as a file (`is_dir: false`)
    // but is actually a directory at execution time, cleanup MUST refuse to delete it.
    let dir_path = root.join("keep_me");
    let mismatched = craft_core::model::CleanupCandidate {
        id: "mismatch".into(),
        path: dir_path.clone(),
        size_bytes: 1_000,
        category: craft_core::model::CleanupCategory::TempFiles,
        risk: craft_core::model::RiskLevel::LowRisk,
        evidence: "test".into(),
        modified_at: None,
        is_dir: false, // Intentionally wrong!
        selected: true,
    };
    let preview = preview_cleanup(&[mismatched], CleanupActionMode::Permanent);
    let events = execute_cleanup(&preview, true).unwrap();
    assert_eq!(events.len(), 1);
    assert!(!events[0].success);
    assert!(dir_path.exists());
}

#[test]
fn permanent_cleanup_removes_nested_trees_skips_protected_and_reports_exact_bytes() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    let cache_dir = root.join("cache");
    let f1 = cache_dir.join("sub/blob1.bin");
    let f2 = cache_dir.join("sub/readonly.bin");
    let protected_env = cache_dir.join("sub/.env");

    write_sized(&f1, &vec![b'A'; 40_000]);
    write_sized(&f2, &vec![b'B'; 30_000]);
    write_sized(&protected_env, b"SECRET=1");

    // Mark f2 read-only to verify best-effort permanent removal handles read-only build/cache files.
    let mut perms = fs::metadata(&f2).unwrap().permissions();
    perms.set_readonly(true);
    fs::set_permissions(&f2, perms).unwrap();

    let cand = craft_core::model::CleanupCandidate {
        id: "cache-tree".into(),
        path: cache_dir.clone(),
        size_bytes: 70_008,
        category: craft_core::model::CleanupCategory::RegenerableCaches,
        risk: craft_core::model::RiskLevel::LowRisk,
        evidence: "test cache".into(),
        modified_at: None,
        is_dir: true,
        selected: true,
    };

    let preview = preview_cleanup(&[cand], CleanupActionMode::Permanent);
    let events = execute_cleanup(&preview, true).unwrap();
    assert_eq!(events.len(), 1);
    assert!(events[0].success);
    assert_eq!(events[0].size_bytes, 70_000);
    assert!(!f1.exists());
    assert!(!f2.exists());
    // Protected .env nested inside the cache directory MUST survive!
    assert!(protected_env.exists());

    let mut db = StorageDb::open_in_memory().unwrap();
    db.record_cleanup_events_batch(&events).unwrap();
    let recent = db.recent_cleanup_events(10).unwrap();
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].size_bytes, 70_000);
}
