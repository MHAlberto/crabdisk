use crate::model::StorageCategory;
use std::path::{Component, Path};

/// Zero-allocation, mutually exclusive file classifier.
///
/// Inspects path components and file extensions directly without allocating `String`s,
/// keeping per-file classification overhead near zero even on 1M+ file scans.
pub fn classify_file(path: &Path) -> StorageCategory {
    let mut is_dev = false;
    let mut is_games = false;
    let mut is_apps = false;
    let mut is_downloads = false;
    let mut is_system = false;

    let mut comp_idx = 0usize;
    let mut saw_appdata_local = false;
    let mut saw_library = false;

    for comp in path.components() {
        let seg = match comp {
            Component::Normal(s) => match s.to_str() {
                Some(v) => v,
                None => {
                    comp_idx += 1;
                    continue;
                }
            },
            _ => continue,
        };

        // On Unix/macOS, Windows drive prefixes like "C:" appear as a leading Normal component.
        // Skip them without advancing `comp_idx` so top-level folder checks remain cross-platform.
        if comp_idx == 0
            && seg.len() == 2
            && seg.as_bytes()[1] == b':'
            && seg.as_bytes()[0].is_ascii_alphabetic()
        {
            continue;
        }

        // 1. Caches & Temp (highest precedence — return immediately)
        if seg.eq_ignore_ascii_case("temp")
            || seg.eq_ignore_ascii_case("tmp")
            || seg.eq_ignore_ascii_case("cache")
            || seg.eq_ignore_ascii_case("caches")
            || seg.eq_ignore_ascii_case(".cache")
            || seg.eq_ignore_ascii_case("crashdumps")
            || seg.eq_ignore_ascii_case("shader cache")
            || seg.eq_ignore_ascii_case("dxcache")
            || seg.eq_ignore_ascii_case("glcache")
            || seg.eq_ignore_ascii_case("code cache")
            || seg.eq_ignore_ascii_case("gpucache")
        {
            return StorageCategory::CachesAndTemp;
        }
        if saw_library && seg.eq_ignore_ascii_case("caches") {
            return StorageCategory::CachesAndTemp;
        }

        // 2. System paths
        if (comp_idx == 0
            && (seg.eq_ignore_ascii_case("windows")
                || seg.eq_ignore_ascii_case("system")
                || seg.eq_ignore_ascii_case("usr")
                || seg.eq_ignore_ascii_case("bin")
                || seg.eq_ignore_ascii_case("sbin")
                || seg.eq_ignore_ascii_case("lib")
                || seg.eq_ignore_ascii_case("lib64")
                || seg.eq_ignore_ascii_case("etc")
                || seg.eq_ignore_ascii_case("boot")))
            || seg.eq_ignore_ascii_case("system volume information")
            || seg.eq_ignore_ascii_case("$recycle.bin")
        {
            is_system = true;
        }

        // 3. Development directories
        if seg.eq_ignore_ascii_case("node_modules")
            || seg.eq_ignore_ascii_case(".git")
            || seg.eq_ignore_ascii_case(".venv")
            || seg.eq_ignore_ascii_case("venv")
            || seg.eq_ignore_ascii_case("__pycache__")
            || seg.eq_ignore_ascii_case(".cargo")
            || seg.eq_ignore_ascii_case(".rustup")
            || seg.eq_ignore_ascii_case(".gradle")
            || seg.eq_ignore_ascii_case(".m2")
            || seg.eq_ignore_ascii_case(".npm")
            || seg.eq_ignore_ascii_case(".pnpm-store")
            || seg.eq_ignore_ascii_case(".yarn")
            || seg.eq_ignore_ascii_case(".next")
            || seg.eq_ignore_ascii_case(".astro")
            || starts_with_ignore_ascii_case(seg, "cmake-build-")
        {
            is_dev = true;
        }

        // 4. Games
        if seg.eq_ignore_ascii_case("steamapps")
            || seg.eq_ignore_ascii_case("epic games")
            || seg.eq_ignore_ascii_case("riot games")
            || seg.eq_ignore_ascii_case("xboxgames")
            || seg.eq_ignore_ascii_case("battle.net")
            || seg.eq_ignore_ascii_case("ubisoft game launcher")
            || seg.eq_ignore_ascii_case("ea games")
        {
            is_games = true;
        }

        // 5. Applications
        if (comp_idx == 0
            && (seg.eq_ignore_ascii_case("program files")
                || seg.eq_ignore_ascii_case("program files (x86)")
                || seg.eq_ignore_ascii_case("applications")
                || seg.eq_ignore_ascii_case("opt")))
            || (saw_appdata_local && seg.eq_ignore_ascii_case("programs"))
        {
            is_apps = true;
        }

        // 6. Downloads
        if seg.eq_ignore_ascii_case("downloads") {
            is_downloads = true;
        }

        if seg.eq_ignore_ascii_case("local") {
            saw_appdata_local = true;
        }
        if seg.eq_ignore_ascii_case("library") {
            saw_library = true;
        }

        comp_idx += 1;
    }

    // Check special filenames (system swap/page files or temp extensions)
    if let Some(fname) = path.file_name().and_then(|s| s.to_str())
        && (fname.eq_ignore_ascii_case("pagefile.sys")
            || fname.eq_ignore_ascii_case("hiberfil.sys")
            || fname.eq_ignore_ascii_case("swapfile.sys"))
    {
        return StorageCategory::System;
    }

    // Check extension using stack buffer (zero heap allocation)
    let mut ext_buf = [0u8; 16];
    let ext_lower: Option<&str> = path.extension().and_then(|e| e.to_str()).and_then(|e| {
        let bytes = e.as_bytes();
        if bytes.len() <= ext_buf.len() {
            for (i, &b) in bytes.iter().enumerate() {
                ext_buf[i] = b.to_ascii_lowercase();
            }
            std::str::from_utf8(&ext_buf[..bytes.len()]).ok()
        } else {
            None
        }
    });

    if matches!(ext_lower, Some("tmp" | "temp" | "bak" | "dmp")) {
        return StorageCategory::CachesAndTemp;
    }

    // Enforce deterministic precedence
    if is_system {
        return StorageCategory::System;
    }
    if is_dev {
        return StorageCategory::Development;
    }
    if is_games {
        return StorageCategory::Games;
    }
    if is_apps {
        return StorageCategory::Applications;
    }
    if is_downloads {
        return StorageCategory::Downloads;
    }

    if let Some(ext) = ext_lower {
        return classify_extension(ext);
    }

    StorageCategory::Other
}

fn starts_with_ignore_ascii_case(haystack: &str, prefix: &str) -> bool {
    haystack
        .get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

fn classify_extension(ext: &str) -> StorageCategory {
    match ext {
        // Documents
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp"
        | "txt" | "md" | "rtf" | "csv" | "epub" | "tex" | "typ" | "pages" | "numbers" | "key" => {
            StorageCategory::Documents
        }
        // Images
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "svg" | "ico" | "tif" | "tiff"
        | "heic" | "heif" | "raw" | "cr2" | "nef" | "arw" | "dng" | "psd" | "ai" | "avif" => {
            StorageCategory::Images
        }
        // Videos
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "flv" | "m4v" | "mpg" | "mpeg" | "3gp" => {
            StorageCategory::Videos
        }
        // Audio
        "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a" | "wma" | "opus" | "aiff" | "mid"
        | "midi" => StorageCategory::Audio,
        // Development source / build
        "rs" | "toml" | "js" | "jsx" | "ts" | "tsx" | "py" | "c" | "h" | "cpp" | "hpp" | "cc"
        | "go" | "java" | "kt" | "cs" | "swift" | "rb" | "php" | "html" | "css" | "scss"
        | "json" | "yaml" | "yml" | "sql" | "sh" | "ps1" | "bat" | "wasm" | "rlib" | "pdb"
        | "obj" | "o" | "a" | "pyc" | "class" => StorageCategory::Development,
        // Applications / binaries
        "exe" | "msi" | "dll" | "app" | "dmg" | "pkg" | "deb" | "rpm" | "appimage" | "so"
        | "dylib" => StorageCategory::Applications,
        // Temp / logs
        "log" | "tmp" | "temp" | "bak" | "cache" | "dmp" => StorageCategory::CachesAndTemp,
        _ => StorageCategory::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn classifies_extensions_and_paths_exclusively() {
        assert_eq!(
            classify_file(&PathBuf::from("C:/Users/Test/Documents/report.pdf")),
            StorageCategory::Documents
        );
        assert_eq!(
            classify_file(&PathBuf::from("C:/Users/Test/Pictures/photo.png")),
            StorageCategory::Images
        );
        assert_eq!(
            classify_file(&PathBuf::from("C:/Users/Test/Videos/clip.mkv")),
            StorageCategory::Videos
        );
        assert_eq!(
            classify_file(&PathBuf::from("C:/Users/Test/Music/song.flac")),
            StorageCategory::Audio
        );
        assert_eq!(
            classify_file(&PathBuf::from("C:/Users/Test/AppData/Local/Temp/foo.pdf")),
            StorageCategory::CachesAndTemp
        );
        assert_eq!(
            classify_file(&PathBuf::from("C:/Projects/app/node_modules/pkg/index.js")),
            StorageCategory::Development
        );
        assert_eq!(
            classify_file(&PathBuf::from("C:/Windows/System32/kernel32.dll")),
            StorageCategory::System
        );
        assert_eq!(
            classify_file(&PathBuf::from(
                "D:/SteamLibrary/steamapps/common/Game/game.exe"
            )),
            StorageCategory::Games
        );
    }
}
