pub mod engine;
pub mod rules;

pub use engine::{
    CleanupPreview, build_candidates, execute_cleanup, execute_cleanup_with_progress,
    preview_cleanup,
};
pub use rules::{classify_candidate_risk, is_protected_path};
