//! Standalone BioArc scope checks, adapted from the OMP BioArc policy.
//!
//! These are advisory checks, not a sandbox. Filesystem races, hard links,
//! mounts, and side effects of external programs require OS-level isolation.

use std::path::{Component, Path, PathBuf};

const ROOT_SAFE_FILES: &[&str] = &[
    "package.json",
    "pnpm-lock.yaml",
    "pnpm-workspace.yaml",
    "turbo.json",
];

/// An active target and any explicitly expanded target folders, relative to root.
#[derive(Debug, Clone)]
pub struct Scope {
    root: PathBuf,
    target: Option<PathBuf>,
    expanded: Vec<PathBuf>,
}

fn valid_folder(path: &Path) -> bool {
    let mut parts = path.components();
    matches!(parts.next(), Some(Component::Normal(s)) if s == "apps" || s == "packages")
        && matches!(parts.next(), Some(Component::Normal(_)))
        && parts.next().is_none()
}

impl Scope {
    /// Root must already exist. Invalid target or expansion folders fail closed.
    pub fn new(root: &Path, target: Option<&Path>, expanded: &[PathBuf]) -> std::io::Result<Self> {
        if target.is_some_and(|p| !valid_folder(p)) || expanded.iter().any(|p| !valid_folder(p)) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "invalid target folder",
            ));
        }
        let root = root.canonicalize()?;
        if !root.is_dir() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "root is not a directory",
            ));
        }
        Ok(Self {
            root,
            target: target.map(Path::to_path_buf),
            expanded: expanded.to_vec(),
        })
    }

    /// Checks a root-relative or absolute path. Parent traversal and existing
    /// symlinks are rejected even if they would resolve back inside the scope.
    pub fn allows_write(&self, path: &Path) -> bool {
        let Some(target) = &self.target else {
            return false;
        };
        let rel = if path.is_absolute() {
            match path.strip_prefix(&self.root) {
                Ok(p) => p,
                Err(_) => return false,
            }
        } else {
            path
        };
        if rel.as_os_str().is_empty()
            || rel.components().any(|c| !matches!(c, Component::Normal(_)))
        {
            return false;
        }
        let permitted = ROOT_SAFE_FILES.iter().any(|f| rel == Path::new(f))
            || (rel.starts_with(target) && rel != target)
            || self.expanded.iter().any(|p| rel.starts_with(p) && rel != p);
        if !permitted {
            return false;
        }
        let mut current = self.root.clone();
        for component in rel.components() {
            current.push(component.as_os_str());
            match std::fs::symlink_metadata(&current) {
                Ok(meta) if meta.file_type().is_symlink() => return false,
                Ok(_) => {}
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return false,
            }
        }
        true
    }

    /// Returns a reason to require review. This intentionally does not attempt
    /// to prove arbitrary shell commands safe: expansions, scripts, redirection,
    /// and program side effects make command-string filtering insufficient.
    pub fn command_guard_reason(&self, command: &str) -> Option<&'static str> {
        if self.target.is_none() {
            return Some("No BioArc target is selected.");
        }
        // Only simple unquoted words are recognized. Even approved programs may
        // execute hooks, scripts or configured helpers, and can modify files.
        if command
            .chars()
            .any(|c| !(c.is_ascii_alphanumeric() || " _-./=@,:+".contains(c)))
        {
            return Some("Shell syntax requires review.");
        }
        let words: Vec<_> = command.split_whitespace().collect();
        if words.iter().any(|word| {
            let path = Path::new(word);
            let mut parts = path.components();
            if matches!(parts.next(), Some(Component::Normal(s)) if s == "apps" || s == "packages")
            {
                let Some(Component::Normal(name)) = parts.next() else {
                    return true;
                };
                let folder = path.components().take(2).collect::<PathBuf>();
                let _ = name;
                return self.target.as_ref() != Some(&folder) && !self.expanded.contains(&folder);
            }
            (word.contains("..") && !word.starts_with("--filter=")) || path.is_absolute()
        }) {
            return Some("Command mentions an outside or ambiguous path.");
        }
        match words.as_slice() {
            ["pwd" | "true" | "false"] => None,
            ["git", "status" | "diff" | "log"] => None,
            ["ls", rest @ ..]
                if rest.iter().all(|w| {
                    !w.starts_with('-') || matches!(*w, "-a" | "-l" | "-la" | "-al" | "-1")
                }) =>
            {
                None
            }
            ["cat", rest @ ..] if !rest.is_empty() && rest.iter().all(|w| !w.starts_with('-')) => {
                None
            }
            ["rg", rest @ ..]
                if !rest.is_empty()
                    && rest.iter().all(|w| {
                        !w.starts_with('-')
                            || matches!(*w, "-n" | "-i" | "-l" | "-F" | "--files" | "--hidden")
                    }) =>
            {
                None
            }
            ["pnpm", "--filter", filter, "run", task]
                if !filter.starts_with('-')
                    && matches!(*task, "build" | "check-types" | "test:run" | "validate") =>
            {
                None
            }
            ["pnpm", "turbo", "run", rest @ ..]
                if !rest.is_empty()
                    && rest.iter().all(|word| {
                        matches!(*word, "build" | "check-types" | "test:run" | "validate")
                            || word.starts_with("--filter=")
                    }) =>
            {
                None
            }
            _ => Some("Command requires review; shell filtering is not a sandbox."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!(
                "bioarc-policy-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(p.join("apps/a")).unwrap();
            std::fs::create_dir_all(p.join("packages/b")).unwrap();
            Self(p.canonicalize().unwrap())
        }
        fn scope(&self) -> Scope {
            Scope::new(
                &self.0,
                Some(Path::new("apps/a")),
                &[PathBuf::from("packages/b")],
            )
            .unwrap()
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn scope_and_root_files() {
        let f = Fixture::new();
        let s = f.scope();
        for p in [
            "apps/a/src/new.ts",
            "packages/b/package.json",
            "package.json",
            "pnpm-lock.yaml",
            "pnpm-workspace.yaml",
            "turbo.json",
        ] {
            assert!(s.allows_write(Path::new(p)), "{p}");
        }
        for p in [
            "apps/a",
            "packages/b",
            "apps/other/file",
            "packages/bad/file",
            "other.json",
            "apps/a/../../package.json",
            "../outside",
        ] {
            assert!(!s.allows_write(Path::new(p)), "{p}");
        }
        assert!(s.allows_write(&f.0.join("apps/a/file")));
        assert!(!s.allows_write(&f.0.parent().unwrap().join("outside")));
        let none = Scope::new(&f.0, None, &[]).unwrap();
        assert!(!none.allows_write(Path::new("package.json")));
        assert!(Scope::new(&f.0, Some(Path::new("apps/a/..")), &[]).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinks_in_existing_and_missing_paths() {
        let f = Fixture::new();
        std::os::unix::fs::symlink("../../packages/b", f.0.join("apps/a/link")).unwrap();
        std::os::unix::fs::symlink("missing", f.0.join("apps/a/dangling")).unwrap();
        assert!(!f.scope().allows_write(Path::new("apps/a/link/file")));
        assert!(!f.scope().allows_write(Path::new("apps/a/dangling/file")));
    }

    #[test]
    fn shell_checks_require_review_for_ambiguous_commands() {
        let f = Fixture::new();
        let s = f.scope();
        assert_eq!(s.command_guard_reason("pwd"), None);
        assert_eq!(s.command_guard_reason("git status"), None);
        assert_eq!(s.command_guard_reason("ls -la apps/a"), None);
        assert_eq!(s.command_guard_reason("cat apps/a/package.json"), None);
        assert_eq!(s.command_guard_reason("rg -n TODO apps/a"), None);
        assert_eq!(
            s.command_guard_reason("pnpm --filter @bioarc/form run build"),
            None
        );
        assert_eq!(
            s.command_guard_reason("pnpm turbo run build check-types --filter=@bioarc/form..."),
            None
        );
        // Validation scripts and Git configuration can still have side effects.
        assert!(s.command_guard_reason("pnpm turbo run install").is_some());
        for cmd in [
            "",
            "rm apps/a/file; git status",
            "echo hi > apps/a/file",
            "$(touch file)",
            "pnpm --filter x install",
            "pwd; rm x",
            "cat apps/other/file",
        ] {
            assert!(s.command_guard_reason(cmd).is_some(), "{cmd}");
        }
        assert!(
            Scope::new(&f.0, None, &[])
                .unwrap()
                .command_guard_reason("pwd")
                .is_some()
        );
    }
}
