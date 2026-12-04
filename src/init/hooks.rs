//! Plan changes to the ai-summary hooks without touching other entries.
//! Uses exact command ownership across PreToolUse and PostToolUse events.

use serde_json::{json, Value};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

pub(super) struct HookSpec {
    pub(super) name: &'static str,
    pub(super) script: &'static str,
    pub(super) event: &'static str,
    pub(super) matcher: &'static str,
}

const PREBASH: HookSpec = HookSpec {
    name: "ai-summary-prebash.sh",
    script: include_str!("../../hooks/prebash.sh"),
    event: "PreToolUse",
    matcher: "Bash",
};

const POSTWEBFETCH: HookSpec = HookSpec {
    name: "ai-summary-postwebfetch.sh",
    script: include_str!("../../hooks/postwebfetch.sh"),
    event: "PostToolUse",
    matcher: "WebFetch",
};

const POSTWEBSEARCH: HookSpec = HookSpec {
    name: "ai-summary-postwebsearch.sh",
    script: include_str!("../../hooks/postwebsearch.sh"),
    event: "PostToolUse",
    matcher: "WebSearch",
};

const PREWEBFETCH_FAST: HookSpec = HookSpec {
    name: "ai-summary-prewebfetch.sh",
    script: include_str!("../../hooks/prewebfetch.sh"),
    event: "PreToolUse",
    matcher: "WebFetch",
};

/// Every hook script filename ever owned by ai-summary (current + legacy v3.1).
pub(super) const ALL_OWNED_NAMES: [&str; 5] = [
    "ai-summary-prebash.sh",
    "ai-summary-prewebfetch.sh",
    "ai-summary-prewebsearch.sh",
    "ai-summary-postwebfetch.sh",
    "ai-summary-postwebsearch.sh",
];

pub(super) fn active_scripts(fast_intercept: bool) -> [HookSpec; 3] {
    if fast_intercept {
        [PREBASH, PREWEBFETCH_FAST, POSTWEBSEARCH]
    } else {
        [PREBASH, POSTWEBFETCH, POSTWEBSEARCH]
    }
}

pub(super) fn plan(
    path: &Path,
    folder: &Path,
    uninstall: bool,
    fast_intercept: bool,
) -> Result<Option<Vec<u8>>, String> {
    let mut settings = match fs::read(path) {
        Ok(data) => {
            serde_json::from_slice::<Value>(&data).map_err(|_| "invalid Claude settings JSON")?
        }
        Err(error) if error.kind() == ErrorKind::NotFound && uninstall => return Ok(None),
        Err(error) if error.kind() == ErrorKind::NotFound => json!({}),
        Err(error) => return Err(format!("cannot read Claude settings: {error}")),
    };
    let original = settings.clone();
    let root = settings
        .as_object_mut()
        .ok_or("Claude settings must be a JSON object")?;
    if uninstall && root.get("hooks").is_none() {
        return Ok(None);
    }
    let hooks = root
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or("Claude hooks must be a JSON object")?;

    let owned_commands: Vec<(String, String)> = ALL_OWNED_NAMES
        .iter()
        .map(|name| {
            let raw = folder.join(name).to_string_lossy().into_owned();
            (quote(&raw), raw)
        })
        .collect();

    // Strip all owned ai-summary entries from both PreToolUse and PostToolUse.
    for event in ["PreToolUse", "PostToolUse"] {
        if let Some(groups) = hooks.get_mut(event) {
            let groups = groups
                .as_array_mut()
                .ok_or_else(|| format!("Claude {event} hooks must be an array"))?;
            strip_owned(groups, &owned_commands);
            if groups.is_empty() {
                hooks.remove(event);
            }
        }
    }

    if !uninstall {
        for spec in active_scripts(fast_intercept) {
            let raw = folder.join(spec.name).to_string_lossy().into_owned();
            let command = quote(&raw);
            let groups = hooks
                .entry(spec.event)
                .or_insert_with(|| json!([]))
                .as_array_mut()
                .ok_or_else(|| format!("Claude {} hooks must be an array", spec.event))?;
            groups.push(json!({
                "matcher": spec.matcher,
                "hooks": [{"type": "command", "command": command}]
            }));
        }
    }

    if uninstall && hooks.is_empty() {
        root.remove("hooks");
    }
    if settings == original {
        return Ok(None);
    }
    let mut bytes =
        serde_json::to_vec_pretty(&settings).map_err(|_| "cannot encode Claude settings")?;
    bytes.push(b'\n');
    Ok(Some(bytes))
}

fn strip_owned(groups: &mut Vec<Value>, owned: &[(String, String)]) {
    groups.retain_mut(|group| {
        let Some(children) = group.get_mut("hooks").and_then(Value::as_array_mut) else {
            return true;
        };
        let previous = children.len();
        children.retain(|child| {
            !owned.iter().any(|(quoted, raw)| {
                child["type"] == "command"
                    && child["command"]
                        .as_str()
                        .is_some_and(|value| value == raw || value == quoted)
            })
        });
        children.len() == previous || !children.is_empty()
    });
}

fn quote(path: &str) -> String {
    if path
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"/_.-".contains(&byte))
    {
        return path.to_owned();
    }
    format!("'{}'", path.replace('\'', r"'\''"))
}

pub(super) fn path_for_update(path: PathBuf) -> Result<PathBuf, String> {
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_symlink() => fs::canonicalize(path)
            .map_err(|error| format!("cannot resolve Claude configuration link: {error}")),
        Ok(_) => Ok(path),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(path),
        Err(error) => Err(format!("cannot inspect Claude configuration: {error}")),
    }
}
