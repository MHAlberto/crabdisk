use craft_scanner::{PortableScanner, ScanBackend, ScanControl, ScanRequest};
use std::env;
use std::path::PathBuf;
use std::time::Instant;

fn main() {
    let target = env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| env::current_dir().expect("current dir"));

    let scanner = PortableScanner;
    let req = ScanRequest::for_folder(target.clone());
    let ctrl = ScanControl::new();

    // Cold/First pass
    let t0 = Instant::now();
    let res1 = scanner.scan(&req, &ctrl, None).expect("scan 1");
    let d1 = t0.elapsed();

    // Warm/Second pass
    let t1 = Instant::now();
    let res2 = scanner.scan(&req, &ctrl, None).expect("scan 2");
    let d2 = t1.elapsed();

    println!("Crab Space Scanner Benchmark (Release)");
    println!("Target:  {}", target.display());
    println!("Threads: {}", req.max_threads);
    println!(
        "Pass 1:  {:.2} ms ({} files, {} dirs, {} bytes, {} errors)",
        d1.as_secs_f64() * 1000.0,
        res1.file_count,
        res1.dir_count,
        res1.scanned_logical_bytes,
        res1.error_count
    );
    println!(
        "Pass 2:  {:.2} ms ({} files, {} dirs, {} bytes, {} errors)",
        d2.as_secs_f64() * 1000.0,
        res2.file_count,
        res2.dir_count,
        res2.scanned_logical_bytes,
        res2.error_count
    );
}
