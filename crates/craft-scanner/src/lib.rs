pub mod backend;
pub mod dev_detector;
pub mod duplicates;
pub mod portable;
pub mod watcher;

pub use backend::{ScanBackend, ScanControl, ScanRequest};
pub use duplicates::{DuplicateConfig, find_duplicates};
pub use portable::PortableScanner;
