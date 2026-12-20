//! BioArc workspace discovery and context, independent of UI integration.
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::path::{Component, Path, PathBuf};
use std::{fs, process::Command};

pub const CANONICAL_WORKSPACE_ROOT: &str = "/home/rick/workspaces/bioarc/modules-monorepo";
/// Only sessions started inside this project enable BioArc commands and policy.
pub const ACTIVATION_ROOT: &str = "/home/rick/workspaces/bioarc/BioArc";

pub fn active_workspace_root(cwd: &Path) -> Option<PathBuf> {
    if !is_canonical_workspace_path(cwd, Path::new(ACTIVATION_ROOT)) {
        return None;
    }
    find_workspace_root(
        Path::new(CANONICAL_WORKSPACE_ROOT),
        Path::new(CANONICAL_WORKSPACE_ROOT),
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TargetKind {
    App,
    Package,
}
impl TargetKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::App => "app",
            Self::Package => "package",
        }
    }
}
#[derive(Clone, Debug)]
pub struct Target {
    pub name: String,
    pub folder: String,
    pub kind: TargetKind,
    pub path: PathBuf,
    pub manifest: serde_json::Value,
}
#[derive(Clone, Debug)]
pub struct Workspace {
    pub root: PathBuf,
    pub targets: Vec<Target>,
}
#[derive(Clone, Debug)]
pub enum TargetResolution<'a> {
    Match(&'a Target),
    Ambiguous(Vec<&'a Target>),
    Missing,
}

// Normalize lexically, as Node's path.resolve does, without following symlinks.
fn absolute(path: &Path) -> PathBuf {
    let input = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_default().join(path)
    };
    let mut result = PathBuf::new();
    for c in input.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                result.pop();
            }
            other => result.push(other.as_os_str()),
        }
    }
    result
}
pub fn is_canonical_workspace_path(start: &Path, workspace_root: &Path) -> bool {
    absolute(start).starts_with(absolute(workspace_root))
}
pub fn find_workspace_root(start: &Path, workspace_root: &Path) -> Option<PathBuf> {
    let root = absolute(workspace_root);
    if is_canonical_workspace_path(start, &root)
        && root.join("turbo.json").exists()
        && root.join("pnpm-workspace.yaml").exists()
    {
        Some(root)
    } else {
        None
    }
}
pub fn discover_targets(root: &Path) -> Vec<Target> {
    let mut targets = Vec::new();
    for (folder, kind) in [("apps", TargetKind::App), ("packages", TargetKind::Package)] {
        let Ok(entries) = fs::read_dir(root.join(folder)) else {
            continue;
        };
        let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let Ok(data) = fs::read(entry.path().join("package.json")) else {
                continue;
            };
            let Ok(manifest) = serde_json::from_slice::<serde_json::Value>(&data) else {
                continue;
            };
            let Some(name) = manifest
                .get("name")
                .and_then(|n| n.as_str())
                .map(str::to_owned)
            else {
                continue;
            };
            let dir = entry.file_name().to_string_lossy().into_owned();
            targets.push(Target {
                name,
                folder: format!("{folder}/{dir}"),
                kind: kind.clone(),
                path: entry.path(),
                manifest,
            });
        }
    }
    targets
}
pub fn load_workspace(root: &Path) -> Workspace {
    Workspace {
        root: root.to_path_buf(),
        targets: discover_targets(root),
    }
}
fn dependency_names(target: &Target) -> impl Iterator<Item = &str> {
    ["dependencies", "optionalDependencies", "peerDependencies"]
        .into_iter()
        .flat_map(|key| {
            target
                .manifest
                .get(key)
                .and_then(|v| v.as_object())
                .into_iter()
                .flat_map(|o| o.keys().map(String::as_str))
        })
}
pub fn dependency_closure<'a>(target: Option<&Target>, targets: &'a [Target]) -> Vec<&'a str> {
    fn visit<'a>(
        name: &str,
        by_name: &HashMap<&str, &'a Target>,
        seen: &mut HashSet<String>,
        result: &mut Vec<&'a str>,
    ) {
        let Some(item) = by_name.get(name) else {
            return;
        };
        if !seen.insert(name.to_owned()) {
            return;
        }
        result.push(item.name.as_str());
        for dep in dependency_names(item) {
            visit(dep, by_name, seen, result);
        }
    }
    let by_name = targets.iter().map(|t| (t.name.as_str(), t)).collect();
    let mut result = Vec::new();
    if let Some(target) = target {
        visit(&target.name, &by_name, &mut HashSet::new(), &mut result);
    }
    result
}
pub fn reverse_consumers<'a>(target: Option<&Target>, targets: &'a [Target]) -> Vec<&'a Target> {
    let Some(target) = target else {
        return Vec::new();
    };
    let mut queue: VecDeque<_> = targets
        .iter()
        .filter(|t| t.name != target.name && dependency_names(t).any(|d| d == target.name))
        .collect();
    let mut seen: HashSet<String> = queue.iter().map(|t| t.name.clone()).collect();
    let mut result = Vec::new();
    while let Some(item) = queue.pop_front() {
        result.push(item);
        for candidate in targets {
            if !seen.contains(&candidate.name)
                && dependency_names(candidate).any(|d| d == item.name)
            {
                seen.insert(candidate.name.clone());
                queue.push_back(candidate);
            }
        }
    }
    result
}
pub fn resolve_target_detailed<'a>(targets: &'a [Target], query: &str) -> TargetResolution<'a> {
    let query = query.trim();
    if query.is_empty() {
        return TargetResolution::Missing;
    }
    let matches: Vec<_> = targets
        .iter()
        .filter(|t| {
            t.name == query || t.folder == query || t.folder.rsplit('/').next() == Some(query)
        })
        .collect();
    match matches.len() {
        0 => TargetResolution::Missing,
        1 => TargetResolution::Match(matches[0]),
        _ => TargetResolution::Ambiguous(matches),
    }
}
pub fn resolve_target<'a>(targets: &'a [Target], query: &str) -> Option<&'a Target> {
    if let TargetResolution::Match(t) = resolve_target_detailed(targets, query) {
        Some(t)
    } else {
        None
    }
}
pub fn format_resolution(query: &str, resolution: &TargetResolution<'_>) -> String {
    match resolution {
        TargetResolution::Ambiguous(c) => format!(
            "Target '{}' is ambiguous; choose one of: {}.",
            query.trim(),
            c.iter()
                .map(|t| format!("{} ({})", t.name, t.folder))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        _ => format!("Unknown target '{}'.", query.trim()),
    }
}
pub fn validation_plan(target: &Target) -> Vec<String> {
    let scripts = target.manifest.get("scripts").and_then(|s| s.as_object());
    let has_script = |key: &str| {
        scripts
            .and_then(|s| s.get(key))
            .is_some_and(|v| v.as_str().is_some_and(|s| !s.is_empty()))
    };
    if target.kind == TargetKind::App && has_script("validate") {
        return vec![format!("pnpm --filter {} run validate", target.name)];
    }
    let mut tasks = vec!["build"];
    if has_script("check-types") || target.kind == TargetKind::Package {
        tasks.push("check-types");
    }
    if has_script("test:run") || target.kind == TargetKind::Package {
        tasks.push("test:run");
    }
    vec![format!(
        "pnpm turbo run {} --filter={}...",
        tasks.join(" "),
        target.name
    )]
}
pub fn read_text(file: &Path, max: usize) -> String {
    fs::read_to_string(file)
        .map(|s| s.chars().take(max).collect())
        .unwrap_or_default()
}
pub fn default_metadata_path(defaults_root: &Path, target: &Target) -> PathBuf {
    defaults_root
        .join(format!("{}s", target.kind.as_str()))
        .join(format!(
            "{}.yaml",
            target.folder.rsplit('/').next().unwrap_or("")
        ))
}
pub fn git_status(root: &Path) -> String {
    match Command::new("git")
        .args(["status", "--short"])
        .current_dir(root)
        .output()
    {
        Ok(output) if output.status.success() => {
            let s = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if s.is_empty() { "clean".into() } else { s }
        }
        _ => "unavailable".into(),
    }
}
pub fn format_targets(targets: &[Target]) -> String {
    if targets.is_empty() {
        return "No package manifests found.".into();
    }
    targets
        .iter()
        .map(|t| format!("{}  ({}, {})", t.name, t.kind.as_str(), t.folder))
        .collect::<Vec<_>>()
        .join("\n")
}
/// `defaults_root` is the directory containing standards.yaml, apps/, and packages/.
pub fn target_doc(
    workspace: Option<&Workspace>,
    target: Option<&Target>,
    expanded: &BTreeSet<String>,
    defaults_root: &Path,
) -> String {
    let (Some(workspace), Some(target)) = (workspace, target) else {
        return "No Bioarc target selected.".into();
    };
    let closure = dependency_closure(Some(target), &workspace.targets).join(", ");
    let consumers = reverse_consumers(Some(target), &workspace.targets)
        .iter()
        .map(|t| t.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let text = |key: &str, default: &str| {
        target
            .manifest
            .get(key)
            .and_then(|v| v.as_str())
            .unwrap_or(default)
            .to_owned()
    };
    let mut lines = vec![
        format!("# {}", target.name),
        format!("- Type: {}", target.kind.as_str()),
        format!("- Folder: {}", target.folder),
        format!("- Version: {}", text("version", "unknown")),
        format!(
            "- Private: {}",
            if target
                .manifest
                .get("private")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                "yes"
            } else {
                "no"
            }
        ),
        format!("- Description: {}", text("description", "not declared")),
        format!(
            "- Dependencies in workspace closure: {}",
            if closure.is_empty() { "none" } else { &closure }
        ),
        format!(
            "- Reverse consumers: {}",
            if consumers.is_empty() {
                "none discovered"
            } else {
                &consumers
            }
        ),
        format!(
            "- Expanded write folders: {}",
            if expanded.is_empty() {
                "none".to_string()
            } else {
                expanded.iter().cloned().collect::<Vec<_>>().join(", ")
            }
        ),
        "## Scripts".into(),
    ];
    if let Some(scripts) = target.manifest.get("scripts").and_then(|v| v.as_object()) {
        for (name, cmd) in scripts {
            lines.push(format!("- {name}: {}", cmd.as_str().unwrap_or("")));
        }
    }
    lines.push("## Validation".into());
    lines.extend(validation_plan(target).iter().map(|v| format!("- {v}")));
    let rules = [
        read_text(&workspace.root.join("AGENTS.md"), 8000),
        read_text(&workspace.root.join("README.md"), 4000),
    ]
    .into_iter()
    .filter(|v| !v.is_empty())
    .collect::<Vec<_>>()
    .join("\n\n");
    for (heading, content) in [
        (
            "Bioarc development standards",
            read_text(&defaults_root.join("standards.yaml"), 12000),
        ),
        (
            "Bioarc default metadata",
            read_text(&default_metadata_path(defaults_root, target), 6000),
        ),
        (
            "Bioarc metadata",
            read_text(&target.path.join("bioarc.yaml"), 6000),
        ),
        (
            "Target README",
            read_text(&target.path.join("README.md"), 6000),
        ),
        ("Repository rules", rules),
    ] {
        if !content.is_empty() {
            lines.push(format!("\n## {heading}\n{content}"));
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;
    fn write(root: &Path, name: &str, data: &str) {
        let p = root.join(name);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, data).unwrap();
    }
    fn fixture() -> TempDir {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(root, "turbo.json", "{}");
        write(root, "pnpm-workspace.yaml", "packages: []");
        write(
            root,
            "apps/shared/package.json",
            r#"{"name":"web","scripts":{"validate":"run"},"dependencies":{"lib":"*"}}"#,
        );
        write(
            root,
            "packages/shared/package.json",
            r#"{"name":"lib","version":"1","peerDependencies":{"core":"*"}}"#,
        );
        write(
            root,
            "packages/core/package.json",
            r#"{"name":"core","optionalDependencies":{"lib":"*"}}"#,
        );
        write(root, "packages/bad/package.json", "not json");
        temp
    }
    #[test]
    fn activation_is_limited_to_bioarc_project() {
        let project = Path::new(ACTIVATION_ROOT);
        assert!(is_canonical_workspace_path(project, project));
        assert!(is_canonical_workspace_path(
            &project.join("code/core"),
            project
        ));
        assert!(!is_canonical_workspace_path(
            Path::new(CANONICAL_WORKSPACE_ROOT),
            project
        ));
        assert!(!is_canonical_workspace_path(
            &project.join("../modules-monorepo"),
            project
        ));
        assert!(active_workspace_root(Path::new(CANONICAL_WORKSPACE_ROOT)).is_none());
    }
    #[test]
    fn only_canonical_workspace_and_valid_targets() {
        let temp = fixture();
        let root = temp.path();
        assert_eq!(
            find_workspace_root(&root.join("apps/shared"), root),
            Some(root.to_path_buf())
        );
        assert!(
            find_workspace_root(
                &root.with_file_name(format!(
                    "{}-other",
                    root.file_name().unwrap().to_string_lossy()
                )),
                root
            )
            .is_none()
        );
        fs::remove_file(root.join("turbo.json")).unwrap();
        assert!(find_workspace_root(root, root).is_none());
        let workspace = load_workspace(root);
        assert_eq!(
            workspace
                .targets
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["web", "core", "lib"]
        );
        assert!(
            matches!(resolve_target_detailed(&workspace.targets, "shared"), TargetResolution::Ambiguous(ref a) if a.len() == 2)
        );
        assert_eq!(
            resolve_target(&workspace.targets, " apps/shared ")
                .unwrap()
                .name,
            "web"
        );
        assert!(resolve_target(&workspace.targets, "missing").is_none());
    }
    #[test]
    fn graph_validation_and_context() {
        let temp = fixture();
        let root = temp.path();
        write(root, "apps/shared/bioarc.yaml", "domain: test");
        write(root, "AGENTS.md", "rules here");
        write(root, "defaults/standards.yaml", "standards here");
        write(root, "defaults/apps/shared.yaml", "defaults here");
        let workspace = load_workspace(root);
        let web = resolve_target(&workspace.targets, "web").unwrap();
        assert_eq!(
            dependency_closure(Some(web), &workspace.targets),
            vec!["web", "lib", "core"]
        );
        let core = resolve_target(&workspace.targets, "core").unwrap();
        assert_eq!(
            reverse_consumers(Some(core), &workspace.targets)
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["lib", "web", "core"]
        );
        assert_eq!(validation_plan(web), vec!["pnpm --filter web run validate"]);
        assert_eq!(
            validation_plan(core),
            vec!["pnpm turbo run build check-types test:run --filter=core..."]
        );
        let doc = target_doc(
            Some(&workspace),
            Some(web),
            &BTreeSet::from(["packages/core".to_string()]),
            &root.join("defaults"),
        );
        for expected in [
            "Dependencies in workspace closure: web, lib, core",
            "Expanded write folders: packages/core",
            "domain: test",
            "rules here",
            "standards here",
            "defaults here",
        ] {
            assert!(doc.contains(expected), "missing {expected} in {doc}");
        }
        assert_eq!(
            target_doc(None, None, &BTreeSet::new(), root),
            "No Bioarc target selected."
        );
    }
}
