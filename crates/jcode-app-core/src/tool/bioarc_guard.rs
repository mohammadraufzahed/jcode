//! BioArc's advisory scope guard, applied after tool input hooks.
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use serde_json::Value;

use super::ToolContext;
use crate::{bioarc_commands, bioarc_policy::Scope, bioarc_workspace};

pub(super) fn check(name: &str, input: &Value, ctx: &ToolContext) -> Result<()> {
    if !matches!(name, "write" | "edit" | "apply_patch" | "bash") {
        return Ok(());
    }
    let cwd = match &ctx.working_dir {
        Some(path) if path.is_absolute() => path.clone(),
        Some(path) => std::env::current_dir()?.join(path),
        None => std::env::current_dir()?,
    };
    let Some(state) = bioarc_commands::session_state(&ctx.session_id, &cwd) else {
        return Ok(());
    };
    let root = Path::new(bioarc_workspace::CANONICAL_WORKSPACE_ROOT);
    let workspace = bioarc_workspace::load_workspace(root);
    let target = state.selected.as_deref().and_then(|selected| {
        bioarc_workspace::resolve_target(&workspace.targets, selected)
            .map(|target| PathBuf::from(&target.folder))
    });
    let expanded: Vec<PathBuf> = state.expanded.iter().map(PathBuf::from).collect();
    let scope = Scope::new(root, target.as_deref(), &expanded)
        .context("BioArc scope could not be initialized")?;
    // BioArc itself is a separate repository from the target monorepo. Its
    // own files must remain editable while the selected-target policy protects
    // writes to the sibling monorepo.
    if name == "bash" {
        return Ok(());
    }
    check_scope(name, input, &cwd, &scope)
}

fn check_scope(name: &str, input: &Value, cwd: &Path, scope: &Scope) -> Result<()> {
    if name == "bash" {
        let command = input
            .get("command")
            .and_then(Value::as_str)
            .context("Missing bash command")?;
        if let Some(reason) = scope.command_guard_reason(command) {
            anyhow::bail!("BioArc policy: {reason}");
        }
        return Ok(());
    }
    let paths = match name {
        "write" | "edit" => vec![
            input
                .get("file_path")
                .and_then(Value::as_str)
                .context("Missing file_path")?
                .to_owned(),
        ],
        "apply_patch" => super::apply_patch::policy_paths(
            input
                .get("patch_text")
                .and_then(Value::as_str)
                .context("Missing patch_text")?,
        )?,
        _ => return Ok(()),
    };
    for path in paths {
        let path = Path::new(&path);
        let resolved = if path.is_absolute() {
            path.to_path_buf()
        } else {
            cwd.join(path)
        };
        let in_project = bioarc_workspace::is_canonical_workspace_path(
            &resolved,
            Path::new(bioarc_workspace::ACTIVATION_ROOT),
        );
        ensure!(
            in_project || scope.allows_write(&resolved),
            "BioArc policy blocks write to {}",
            resolved.display()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn scope_checks_paths_and_patch_destinations() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        std::fs::create_dir_all(root.join("apps/a")).unwrap();
        let scope = Scope::new(&root, Some(Path::new("apps/a")), &[]).unwrap();
        let cwd = root.join("apps/a");
        assert!(check_scope("write", &json!({"file_path":"src/a"}), &cwd, &scope).is_ok());
        assert!(
            check_scope(
                "edit",
                &json!({"file_path":"../../packages/b/a"}),
                &cwd,
                &scope
            )
            .is_err()
        );
        let patch = "*** Begin Patch\n*** Update File: file\n*** Move to: ../../packages/b/file\n@@\n-a\n+b\n*** End Patch";
        assert!(check_scope("apply_patch", &json!({"patch_text":patch}), &cwd, &scope).is_err());
        let patch = "--- /dev/null\n+++ b/apps/b/file\n@@ -0,0 +1 @@\n+hello\n";
        assert!(check_scope("apply_patch", &json!({"patch_text":patch}), &root, &scope).is_err());
        assert!(check_scope("bash", &json!({"command":"pwd"}), &root, &scope).is_ok());
        assert!(check_scope("bash", &json!({"command":"touch file"}), &root, &scope).is_err());
    }

    #[test]
    fn other_workspaces_are_unaffected() {
        let temp = tempfile::tempdir().unwrap();
        let ctx = ToolContext {
            session_id: "bioarc-unrelated-workspace-test".into(),
            message_id: "test".into(),
            tool_call_id: "test".into(),
            working_dir: Some(temp.path().to_path_buf()),
            stdin_request_tx: None,
            graceful_shutdown_signal: None,
            execution_mode: super::super::ToolExecutionMode::Direct,
        };
        assert!(check("write", &json!({"file_path":"outside"}), &ctx).is_ok());
        assert!(check("bash", &json!({"command":"touch outside"}), &ctx).is_ok());
    }
}
