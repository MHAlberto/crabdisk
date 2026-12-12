use crate::backend::ScanControl;
use craft_core::error::CraftResult;
use craft_core::model::{DuplicateCopy, DuplicateGroup};
use craft_platform::fs_meta::{self, FileIdentity};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use walkdir::WalkDir;

const PARTIAL_WINDOW: usize = 4096;

#[derive(Debug, Clone)]
pub struct DuplicateConfig {
    pub root: PathBuf,
    pub min_file_size: u64,
    pub exclusions: Vec<PathBuf>,
    pub verify_byte_for_byte: bool,
}

impl DuplicateConfig {
    pub fn for_root(root: PathBuf) -> Self {
        Self {
            root,
            min_file_size: 1024,
            exclusions: Vec::new(),
            verify_byte_for_byte: true,
        }
    }
}

struct CandidateFile {
    path: PathBuf,
    size: u64,
    modified_at: Option<i64>,
    identity: Option<FileIdentity>,
}

/// 5-phase exact duplicate detector:
/// 1. Group files by exact size.
/// 2. Discard singleton size groups.
/// 3. Filter by partial BLAKE3 hash (head + tail 4 KiB).
/// 4. Compute full BLAKE3 hashes in parallel.
/// 5. Byte-for-byte verification before classifying as exact duplicates.
///
/// Distinguishes hard links from independent copies and never marks all copies for removal.
pub fn find_duplicates(
    config: &DuplicateConfig,
    control: &ScanControl,
) -> CraftResult<Vec<DuplicateGroup>> {
    // Phase 1: Group by file size
    let mut by_size: HashMap<u64, Vec<CandidateFile>> = HashMap::new();
    for entry in WalkDir::new(&config.root)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        if control.is_cancelled() {
            return Ok(Vec::new());
        }
        let path = entry.path();
        if config.exclusions.iter().any(|ex| path.starts_with(ex)) {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(path) else {
            continue;
        };
        if !meta.file_type().is_file() {
            continue;
        }
        let size = meta.len();
        if size < config.min_file_size {
            continue;
        }
        let modified_at = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64);
        let identity = fs_meta::file_identity(&meta);

        by_size.entry(size).or_default().push(CandidateFile {
            path: path.to_path_buf(),
            size,
            modified_at,
            identity,
        });
    }

    // Phase 2: Discard singleton groups
    let multi_size_groups: Vec<(u64, Vec<CandidateFile>)> = by_size
        .into_iter()
        .filter(|(_, files)| files.len() > 1)
        .collect();

    // Phase 3: Partial hash filter
    let mut partial_candidates: Vec<(u64, Vec<CandidateFile>)> = Vec::new();
    for (size, files) in multi_size_groups {
        if control.is_cancelled() {
            return Ok(Vec::new());
        }
        let hashed: Vec<([u8; 32], CandidateFile)> = files
            .into_par_iter()
            .filter_map(|f| partial_hash(&f.path, f.size).ok().map(|h| (h, f)))
            .collect();

        let mut by_partial: HashMap<[u8; 32], Vec<CandidateFile>> = HashMap::new();
        for (h, f) in hashed {
            by_partial.entry(h).or_default().push(f);
        }
        for (_, group) in by_partial {
            if group.len() > 1 {
                partial_candidates.push((size, group));
            }
        }
    }

    // Phase 4: Full BLAKE3 hashing
    let mut results = Vec::new();
    for (size, files) in partial_candidates {
        if control.is_cancelled() {
            return Ok(results);
        }
        let hashed: Vec<(String, CandidateFile)> = files
            .into_par_iter()
            .filter_map(|f| full_blake3_hash(&f.path).ok().map(|h| (h, f)))
            .collect();

        let mut by_full: HashMap<String, Vec<CandidateFile>> = HashMap::new();
        for (h, f) in hashed {
            by_full.entry(h).or_default().push(f);
        }

        // Phase 5: Byte-for-byte verification + hard-link classification
        for (hash_hex, mut group) in by_full {
            if group.len() < 2 {
                continue;
            }
            // Sort oldest first so index 0 is preserved by default.
            group.sort_by_key(|f| f.modified_at.unwrap_or(i64::MAX));

            let verified = if config.verify_byte_for_byte {
                verify_against_reference(&group)
            } else {
                group
            };

            if verified.len() < 2 {
                continue;
            }

            let mut seen_ids: HashSet<FileIdentity> = HashSet::new();
            let mut hardlink_count = 0usize;
            let mut copies = Vec::with_capacity(verified.len());

            for file in verified {
                let is_hardlink_peer = match file.identity {
                    Some(id) if !seen_ids.insert(id) => {
                        hardlink_count += 1;
                        true
                    }
                    _ => false,
                };
                copies.push(DuplicateCopy {
                    path: file.path,
                    modified_at: file.modified_at,
                    is_hardlink_peer,
                    selected_for_removal: false,
                });
            }

            results.push(DuplicateGroup {
                hash_blake3: hash_hex,
                file_size: size,
                copies,
                hardlink_count,
            });
        }
    }

    results.sort_by_key(|b| std::cmp::Reverse(b.recoverable_bytes()));
    Ok(results)
}

fn partial_hash(path: &Path, size: u64) -> std::io::Result<[u8; 32]> {
    let mut file = File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = [0u8; PARTIAL_WINDOW];

    let n = file.read(&mut buf)?;
    hasher.update(&buf[..n]);

    if size > PARTIAL_WINDOW as u64 {
        let tail_offset = size.saturating_sub(PARTIAL_WINDOW as u64);
        file.seek(SeekFrom::Start(tail_offset))?;
        let n_tail = file.read(&mut buf)?;
        hasher.update(&buf[..n_tail]);
    }
    Ok(*hasher.finalize().as_bytes())
}

fn full_blake3_hash(path: &Path) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

fn verify_against_reference(group: &[CandidateFile]) -> Vec<CandidateFile> {
    let Some(reference) = group.first() else {
        return Vec::new();
    };
    let mut confirmed = vec![CandidateFile {
        path: reference.path.clone(),
        size: reference.size,
        modified_at: reference.modified_at,
        identity: reference.identity,
    }];

    for candidate in &group[1..] {
        if files_identical(&reference.path, &candidate.path).unwrap_or(false) {
            confirmed.push(CandidateFile {
                path: candidate.path.clone(),
                size: candidate.size,
                modified_at: candidate.modified_at,
                identity: candidate.identity,
            });
        }
    }
    confirmed
}

fn files_identical(a: &Path, b: &Path) -> std::io::Result<bool> {
    let mut fa = File::open(a)?;
    let mut fb = File::open(b)?;
    let mut ba = [0u8; 65536];
    let mut bb = [0u8; 65536];
    loop {
        let na = fa.read(&mut ba)?;
        let nb = fb.read(&mut bb)?;
        if na != nb {
            return Ok(false);
        }
        if na == 0 {
            return Ok(true);
        }
        if ba[..na] != bb[..nb] {
            return Ok(false);
        }
    }
}
