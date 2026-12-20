//! Session-scoped BioArc commands, shared by the runtime and tool guards.
use crate::bioarc_workspace as workspace;
#[path = "bioarc_defaults.rs"]
mod defaults;

fn target_doc(
    workspace: &workspace::Workspace,
    target: &workspace::Target,
    expanded: &BTreeSet<String>,
) -> String {
    let mut doc = workspace::target_doc(
        Some(workspace),
        Some(target),
        expanded,
        Path::new("/nonexistent-bioarc-defaults"),
    );
    if let Some(standards) = defaults::get("standards.yaml") {
        doc.push_str(&format!("\n\n## Bioarc development standards\n{standards}"));
    }
    let basename = target.folder.rsplit('/').next().unwrap_or("");
    if let Some(metadata) = defaults::get(&format!("{}s/{basename}.yaml", target.kind.as_str())) {
        doc.push_str(&format!("\n\n## Bioarc default metadata\n{metadata}"));
    }
    doc
}
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Debug, Default)]
pub struct SessionState {
    pub selected: Option<String>,
    pub expanded: BTreeSet<String>,
    baseline: String,
}
static STATES: OnceLock<Mutex<HashMap<String, SessionState>>> = OnceLock::new();
fn states() -> &'static Mutex<HashMap<String, SessionState>> {
    STATES.get_or_init(|| Mutex::new(HashMap::new()))
}
fn root(cwd: &Path) -> Option<PathBuf> {
    workspace::active_workspace_root(cwd)
}
pub fn session_state(session_id: &str, cwd: &Path) -> Option<SessionState> {
    root(cwd)?;
    Some(
        states()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(session_id)
            .cloned()
            .unwrap_or_default(),
    )
}
pub fn selected_target(session_id: &str, cwd: &Path) -> Option<String> {
    session_state(session_id, cwd)?.selected
}
pub fn execute(session_id: &str, cwd: &Path, args: &str) -> Option<String> {
    let root = root(cwd)?;
    Some(execute_at(session_id, &root, args))
}
fn execute_at(session_id: &str, root: &Path, args: &str) -> String {
    let workspace = workspace::load_workspace(root);
    let mut parts = args.trim().splitn(2, char::is_whitespace);
    let command = parts.next().unwrap_or("");
    let query = parts.next().unwrap_or("").trim();
    let mut guard = states().lock().unwrap_or_else(|e| e.into_inner());
    let state = guard.entry(session_id.to_owned()).or_default();
    match command {
        "targets" => workspace::format_targets(&workspace.targets),
        "select" | "expand" => {
            if command == "expand" && state.selected.is_none() { return "Select a target first with /bioarc select <app-or-package>.".into(); }
            let resolution = workspace::resolve_target_detailed(&workspace.targets, query);
            let workspace::TargetResolution::Match(target) = &resolution else { return workspace::format_resolution(query, &resolution); };
            if command == "select" {
                state.selected = Some(target.name.clone());
                state.expanded.clear();
                state.baseline = workspace::git_status(root);
                format!("Bioarc target selected: {}\nWritable: {}\nUse /bioarc docs or /bioarc verify for details.", target.name, target.folder)
            } else {
                state.expanded.insert(target.folder.clone());
                format!("Bioarc write scope expanded to {} ({}).", target.name, target.folder)
            }
        }
        "clear" => { *state = SessionState::default(); "Bioarc target cleared. File writes are blocked until a target is selected.".into() }
        "standards" => { let text = defaults::get("standards.yaml").unwrap_or("").to_owned(); if text.is_empty() { "Bioarc standards file unavailable.".into() } else { text } }
        "docs" | "impact" | "status" | "verify" => {
            let Some(target) = state.selected.as_deref().and_then(|name| workspace::resolve_target(&workspace.targets, name)) else { return "Select a target first with /bioarc select <app-or-package>.".into(); };
            match command {
                "docs" => target_doc(&workspace, target, &state.expanded),
                "impact" => format!("Target: {}\n\nInternal dependency closure:\n- {}\n\nAffected consumers:\n- {}", target.name, workspace::dependency_closure(Some(target), &workspace.targets).join("\n- "), { let names = workspace::reverse_consumers(Some(target), &workspace.targets).iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join("\n- "); if names.is_empty() { "none discovered".into() } else { names } }),
                "status" => format!("Target: {}\nRoot: {}\nBaseline: {}\nCurrent git status:\n{}\nExpanded writes: {}", target.name, root.display(), state.baseline, workspace::git_status(root), if state.expanded.is_empty() { "none".into() } else { state.expanded.iter().cloned().collect::<Vec<_>>().join(", ") }),
                _ => format!("Validation plan for {}:\n- {}", target.name, workspace::validation_plan(target).join("\n- ")),
            }
        }
        _ => "Bioarc commands: targets, select <target>, status, docs, impact, standards, verify, expand <target>, clear".into(),
    }
}
pub fn prompt_context(session_id: &str, cwd: &Path) -> Option<String> {
    let root = root(cwd)?;
    let state = session_state(session_id, cwd)?;
    let workspace = workspace::load_workspace(&root);
    let Some(target) = state
        .selected
        .as_deref()
        .and_then(|name| workspace::resolve_target(&workspace.targets, name))
    else {
        return Some(format!(
            "BioArc is active. The project {} is editable. No monorepo target is selected; ask the developer to use /bioarc select <target> before modifying files under {}.",
            workspace::ACTIVATION_ROOT,
            root.display()
        ));
    };
    Some(format!(
        "Bioarc target policy:\n- The BioArc project at {} is editable.\n- Monorepo root: {}\n- Active target: {} ({}) at {}\n- Writable folder: {}\n- Readable internal dependency closure: {}\n- Expanded writable folders: {}\n- Do not modify another app or package without /bioarc expand <target>.\n- Prefer existing code and Bioarc packages over adding dependencies.\n- Required validation: {}\n\n{}",
        workspace::ACTIVATION_ROOT,
        root.display(),
        target.name,
        target.kind.as_str(),
        target.folder,
        target.folder,
        workspace::dependency_closure(Some(target), &workspace.targets).join(", "),
        state
            .expanded
            .iter()
            .cloned()
            .collect::<Vec<_>>()
            .join(", "),
        workspace::validation_plan(target).join("; "),
        target_doc(&workspace, target, &state.expanded)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sessions_are_isolated_and_select_resets_expansion() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["one", "two"] {
            let path = dir.path().join("packages").join(name);
            std::fs::create_dir_all(&path).unwrap();
            std::fs::write(path.join("package.json"), format!(r#"{{"name":"{name}"}}"#)).unwrap();
        }
        assert!(execute_at("test-a", dir.path(), "select one").contains("selected"));
        assert!(execute_at("test-a", dir.path(), "expand two").contains("expanded"));
        assert!(execute_at("test-b", dir.path(), "status").contains("Select a target"));
        assert!(execute_at("test-a", dir.path(), "select two").contains("selected"));
        assert!(execute_at("test-a", dir.path(), "status").contains("Expanded writes: none"));
        execute_at("test-a", dir.path(), "clear");
        assert!(execute_at("test-a", dir.path(), "verify").contains("Select a target"));
        assert!(execute("test-a", dir.path(), "targets").is_none());
    }
}
