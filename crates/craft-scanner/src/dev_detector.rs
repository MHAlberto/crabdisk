use craft_core::model::{DevArtifact, DevProject, DevProjectKind, DirNode};

/// Detects developer projects and build/dependency artifacts directly from an
/// already-scanned `DirNode` tree across 12+ languages and ecosystems without extra disk I/O.
pub fn detect_dev_projects(root: &DirNode) -> Vec<DevProject> {
    let mut projects = Vec::new();
    walk_tree(root, &mut projects);
    projects.sort_by_key(|b| std::cmp::Reverse(b.total_bytes()));
    projects
}

fn walk_tree(node: &DirNode, out: &mut Vec<DevProject>) {
    let lower_name = node.name.to_ascii_lowercase();

    // Standalone global package & build caches
    if matches!(
        lower_name.as_str(),
        ".cargo"
            | ".npm"
            | ".pnpm-store"
            | ".yarn"
            | ".gradle"
            | ".m2"
            | ".nuget"
            | ".pub-cache"
            | ".composer"
            | ".ivy2"
            | ".sbt"
            | "go-build"
            | ".cache"
    ) && node.logical_size > 1_000_000
    {
        out.push(DevProject {
            name: format!("Global Cache ({})", node.name),
            root_path: node.path.clone(),
            kind: DevProjectKind::PackageCache,
            source_bytes: 0,
            artifact_bytes: node.logical_size,
            artifacts: vec![DevArtifact {
                name: node.name.clone(),
                path: node.path.clone(),
                size_bytes: node.logical_size,
                regenerable: true,
                caution_note: Some(
                    "Regenerable package/build cache; dependencies re-download on next build."
                        .to_string(),
                ),
            }],
        });
        return;
    }

    let has_file = |target: &str| {
        node.direct_files
            .iter()
            .any(|f| f.name.eq_ignore_ascii_case(target))
    };
    let has_ext = |ext: &str| {
        node.direct_files.iter().any(|f| {
            f.path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case(ext))
        })
    };
    let find_child = |target: &str| {
        node.children
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(target))
    };

    let mut kind: Option<DevProjectKind> = None;
    let mut artifacts = Vec::new();
    let mut artifact_bytes = 0u64;

    // 1. Rust
    if has_file("Cargo.toml") {
        kind = Some(DevProjectKind::Rust);
        if let Some(dir) = find_child("target") {
            artifact_bytes += dir.logical_size;
            artifacts.push(DevArtifact {
                name: "target".to_string(),
                path: dir.path.clone(),
                size_bytes: dir.logical_size,
                regenerable: true,
                caution_note: Some("Rust Cargo build output (regenerable via cargo build).".into()),
            });
        }
    }

    // 2. JavaScript / TypeScript
    if has_file("package.json") {
        kind = kind.or(Some(DevProjectKind::JavaScript));
        for dir_name in [
            "node_modules",
            "dist",
            ".next",
            ".astro",
            ".nuxt",
            ".svelte-kit",
            ".vite",
            "build",
        ] {
            if let Some(dir) = find_child(dir_name) {
                artifact_bytes += dir.logical_size;
                artifacts.push(DevArtifact {
                    name: dir_name.to_string(),
                    path: dir.path.clone(),
                    size_bytes: dir.logical_size,
                    regenerable: true,
                    caution_note: Some(
                        "JS/TS dependencies or build output (regenerable via package manager)."
                            .into(),
                    ),
                });
            }
        }
    }

    // 3. Python
    if has_file("pyproject.toml") || has_file("requirements.txt") || has_file("setup.py") {
        kind = kind.or(Some(DevProjectKind::Python));
        for (dir_name, caution) in [
            (
                ".venv",
                "Python virtual environment — verify pinned requirements before removing.",
            ),
            (
                "venv",
                "Python virtual environment — verify pinned requirements before removing.",
            ),
            ("__pycache__", "Python bytecode cache (safely regenerable)."),
            (".pytest_cache", "Pytest cache (safely regenerable)."),
            (".mypy_cache", "Mypy type cache (safely regenerable)."),
            (".ruff_cache", "Ruff lint cache (safely regenerable)."),
        ] {
            if let Some(dir) = find_child(dir_name) {
                artifact_bytes += dir.logical_size;
                artifacts.push(DevArtifact {
                    name: dir_name.to_string(),
                    path: dir.path.clone(),
                    size_bytes: dir.logical_size,
                    regenerable: !matches!(dir_name, ".venv" | "venv"),
                    caution_note: Some(caution.to_string()),
                });
            }
        }
    }

    // 4. Go
    if has_file("go.mod") {
        kind = kind.or(Some(DevProjectKind::Go));
        for dir_name in ["vendor", "bin"] {
            if let Some(dir) = find_child(dir_name) {
                artifact_bytes += dir.logical_size;
                artifacts.push(DevArtifact {
                    name: dir_name.to_string(),
                    path: dir.path.clone(),
                    size_bytes: dir.logical_size,
                    regenerable: true,
                    caution_note: Some("Go vendored modules or compiled binaries.".into()),
                });
            }
        }
    }

    // 5. C# / .NET
    if has_ext("csproj") || has_ext("sln") || has_ext("fsproj") {
        kind = kind.or(Some(DevProjectKind::DotNet));
        for dir_name in ["bin", "obj", "packages", ".vs"] {
            if let Some(dir) = find_child(dir_name) {
                artifact_bytes += dir.logical_size;
                artifacts.push(DevArtifact {
                    name: dir_name.to_string(),
                    path: dir.path.clone(),
                    size_bytes: dir.logical_size,
                    regenerable: true,
                    caution_note: Some(
                        ".NET build / NuGet / VS cache (regenerable via dotnet build).".into(),
                    ),
                });
            }
        }
    }

    // 6. Java / Maven
    if has_file("pom.xml") {
        kind = kind.or(Some(DevProjectKind::JavaMaven));
        if let Some(dir) = find_child("target") {
            artifact_bytes += dir.logical_size;
            artifacts.push(DevArtifact {
                name: "target".to_string(),
                path: dir.path.clone(),
                size_bytes: dir.logical_size,
                regenerable: true,
                caution_note: Some("Maven build output (regenerable via mvn package).".into()),
            });
        }
    }

    // 7. Gradle / Android / Kotlin
    if has_file("build.gradle") || has_file("build.gradle.kts") || has_file("gradlew") {
        kind = kind.or(Some(DevProjectKind::Gradle));
        for dir_name in [".gradle", "build", ".cxx"] {
            if let Some(dir) = find_child(dir_name) {
                artifact_bytes += dir.logical_size;
                artifacts.push(DevArtifact {
                    name: dir_name.to_string(),
                    path: dir.path.clone(),
                    size_bytes: dir.logical_size,
                    regenerable: true,
                    caution_note: Some("Gradle / Android build & native C++ cache.".into()),
                });
            }
        }
    }

    // 8. Flutter / Dart
    if has_file("pubspec.yaml") {
        kind = kind.or(Some(DevProjectKind::FlutterDart));
        for dir_name in ["build", ".dart_tool"] {
            if let Some(dir) = find_child(dir_name) {
                artifact_bytes += dir.logical_size;
                artifacts.push(DevArtifact {
                    name: dir_name.to_string(),
                    path: dir.path.clone(),
                    size_bytes: dir.logical_size,
                    regenerable: true,
                    caution_note: Some(
                        "Flutter/Dart build & tool cache (regenerable via flutter pub get).".into(),
                    ),
                });
            }
        }
    }

    // 9. PHP / Composer
    if has_file("composer.json") {
        kind = kind.or(Some(DevProjectKind::Php));
        if let Some(dir) = find_child("vendor") {
            artifact_bytes += dir.logical_size;
            artifacts.push(DevArtifact {
                name: "vendor".to_string(),
                path: dir.path.clone(),
                size_bytes: dir.logical_size,
                regenerable: true,
                caution_note: Some(
                    "Composer dependencies (regenerable via composer install).".into(),
                ),
            });
        }
    }

    // 10. Ruby
    if has_file("Gemfile") {
        kind = kind.or(Some(DevProjectKind::Ruby));
        if let Some(dir) = find_child("vendor") {
            artifact_bytes += dir.logical_size;
            artifacts.push(DevArtifact {
                name: "vendor".to_string(),
                path: dir.path.clone(),
                size_bytes: dir.logical_size,
                regenerable: true,
                caution_note: Some("Bundler gems (regenerable via bundle install).".into()),
            });
        }
    }

    // 11. Swift
    if has_file("Package.swift") {
        kind = kind.or(Some(DevProjectKind::Swift));
        if let Some(dir) = find_child(".build") {
            artifact_bytes += dir.logical_size;
            artifacts.push(DevArtifact {
                name: ".build".to_string(),
                path: dir.path.clone(),
                size_bytes: dir.logical_size,
                regenerable: true,
                caution_note: Some("SwiftPM build cache (regenerable via swift build).".into()),
            });
        }
    }

    // 12. CMake / C++
    if has_file("CMakeLists.txt") {
        kind = kind.or(Some(DevProjectKind::CMake));
        for child in &node.children {
            let cname = child.name.to_ascii_lowercase();
            if cname == "build" || cname.starts_with("cmake-build-") {
                artifact_bytes += child.logical_size;
                artifacts.push(DevArtifact {
                    name: child.name.clone(),
                    path: child.path.clone(),
                    size_bytes: child.logical_size,
                    regenerable: true,
                    caution_note: Some("CMake build directory (regenerable).".into()),
                });
            }
        }
    }

    // 13. Unity / Unreal Engine
    if find_child("ProjectSettings").is_some() || has_ext("uproject") {
        kind = kind.or(Some(DevProjectKind::GameEngine));
        for dir_name in ["Library", "Temp", "Intermediate", "Binaries", "Saved"] {
            if let Some(dir) = find_child(dir_name) {
                artifact_bytes += dir.logical_size;
                artifacts.push(DevArtifact {
                    name: dir_name.to_string(),
                    path: dir.path.clone(),
                    size_bytes: dir.logical_size,
                    regenerable: dir_name != "Saved",
                    caution_note: Some(
                        "Game engine generated cache/build folder (rebuilt on project open)."
                            .into(),
                    ),
                });
            }
        }
    }

    // Git repository metadata (never marked regenerable)
    if let Some(git_dir) = find_child(".git") {
        kind = kind.or(Some(DevProjectKind::Git));
        artifacts.push(DevArtifact {
            name: ".git".to_string(),
            path: git_dir.path.clone(),
            size_bytes: git_dir.logical_size,
            regenerable: false,
            caution_note: Some("Git repository history — PROTECTED. Never delete manually.".into()),
        });
    }

    if let Some(project_kind) = kind {
        let source_bytes = node.logical_size.saturating_sub(artifact_bytes);
        if !artifacts.is_empty() || artifact_bytes > 0 {
            out.push(DevProject {
                name: node.name.clone(),
                root_path: node.path.clone(),
                kind: project_kind,
                source_bytes,
                artifact_bytes,
                artifacts,
            });
        }
        for child in &node.children {
            let cname = child.name.to_ascii_lowercase();
            if matches!(
                cname.as_str(),
                "target"
                    | "node_modules"
                    | ".git"
                    | ".venv"
                    | "venv"
                    | "__pycache__"
                    | "dist"
                    | "obj"
                    | "vendor"
                    | ".dart_tool"
                    | "library"
                    | "intermediate"
            ) {
                continue;
            }
            walk_tree(child, out);
        }
        return;
    }

    for child in &node.children {
        walk_tree(child, out);
    }
}
