//! Install and uninstall the Claude Code integration.
//! Validates both settings and instructions before touching either file.

mod hooks;
mod prompt;

use crate::{commands::fail, storage, subprocess};
use std::{
    env, fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

pub fn run_init(uninstall: bool, with_repomix: bool, fast_intercept: bool) {
    configure(uninstall, fast_intercept).unwrap_or_else(|error| fail(1, &error));
    if uninstall {
        println!("Claude Code integration uninstalled.");
    } else if fast_intercept {
        println!("Claude Code integration installed (mode: WebFetch --fast inline intercept + Bash wrap + non-blocking WebSearch guidance).");
        check_repomix(with_repomix);
    } else {
        println!("Claude Code integration installed (mode: non-blocking PostToolUse guidance + Bash wrap).");
        println!("Tip: use `ai-summary init --fast-intercept` to serve WebFetch directly via zero-LLM `ai-summary --fast`.");
        check_repomix(with_repomix);
    }
}

fn configure(uninstall: bool, fast_intercept: bool) -> Result<(), String> {
    let home = env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .ok_or("HOME or USERPROFILE must be set")?;
    let root = PathBuf::from(home).join(".claude");
    if uninstall && !root.exists() {
        return Ok(());
    }
    let _lock = storage::lock(&root.join(".ai-summary.lock"))
        .map_err(|error| format!("cannot lock Claude configuration: {error}"))?;
    let settings = hooks::path_for_update(root.join("settings.json"))?;
    let instructions = hooks::path_for_update(root.join("CLAUDE.md"))?;
    let hook_dir = root.join("hooks");
    let planned_instructions = prompt::plan(&instructions, uninstall)?;
    let planned_settings = hooks::plan(&settings, &hook_dir, uninstall, fast_intercept)?;
    let active = hooks::active_scripts(fast_intercept);
    if !uninstall {
        for spec in &active {
            write(&hook_dir.join(spec.name), spec.script.as_bytes(), 0o700)?;
        }
    }
    if let Some(bytes) = planned_settings {
        write(&settings, &bytes, 0o600)?;
    }
    if let Some(text) = planned_instructions {
        write(&instructions, text.as_bytes(), 0o600)?;
    }
    for name in hooks::ALL_OWNED_NAMES {
        if uninstall || !active.iter().any(|spec| spec.name == name) {
            match fs::remove_file(hook_dir.join(name)) {
                Ok(()) => {}
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => return Err(format!("cannot remove owned hook: {error}")),
            }
        }
    }
    Ok(())
}

fn write(path: &Path, bytes: &[u8], mode: u32) -> Result<(), String> {
    storage::write_atomic(path, bytes, mode)
        .map_err(|error| format!("cannot save {}: {error}", path.display()))
}

fn check_repomix(install: bool) {
    if subprocess::available(Command::new("repomix").arg("--version")) {
        println!("Optional repomix dependency is installed.");
    } else if install {
        let output = subprocess::capture(
            Command::new("npm").args(["install", "-g", "repomix"]),
            None,
            Duration::from_secs(120),
            subprocess::CONTENT_LIMIT,
        );
        if !output.is_ok_and(|output| output.status.success()) {
            fail(
                1,
                "repomix installation failed; Claude integration is installed",
            );
        }
        println!("Installed optional repomix dependency.");
    }
}
