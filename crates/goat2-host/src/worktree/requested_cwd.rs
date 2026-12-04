//! The working folder a caller asks a new thread to run in, as this host runs it.

use std::path::{Path, PathBuf};

/// A working folder a caller asked for (thread.start, thread.launch, task.create, a remote peer's
/// launch, a UI start), in the form this host runs it. `~` and `~/...` start at THIS host's home
/// (v1 `expandHomePath`, provider-core pathExpansion.ts:4-11: "spawned processes lack shell
/// expansion and would treat literal ~/ paths as relative"); a remote launch is expanded on the
/// receiving host, never with the sender's home. Any other relative path is refused, as v1 does
/// for a linked host (remoteWorkspaceSelection.ts:57-58): a spawn would resolve it against the
/// server's own folder. Surrounding whitespace is dropped (v1 trims); a blank value is None, so
/// the caller uses its default folder as if no cwd had been given.
pub fn requested_cwd(raw: &str) -> Result<Option<String>, String> {
    requested_cwd_with_home(raw, crate::config::home_dir().as_deref())
}

fn requested_cwd_with_home(raw: &str, home: Option<&Path>) -> Result<Option<String>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let rest = if trimmed == "~" {
        Some("")
    } else {
        trimmed
            .strip_prefix("~/")
            .or_else(|| trimmed.strip_prefix("~\\").filter(|_| cfg!(windows)))
    };
    let path = match rest {
        Some(rest) => {
            let home = home.ok_or_else(|| {
                format!("cwd {trimmed} starts with ~, but this machine has no home folder set")
            })?;
            let rest = rest.trim_start_matches(|c| c == '/' || (cfg!(windows) && c == '\\'));
            if rest.is_empty() {
                home.to_path_buf()
            } else {
                home.join(rest)
            }
        }
        None => PathBuf::from(trimmed),
    };
    if !path.is_absolute() {
        return Err(format!(
            "cwd must be an absolute path or start with ~/ on this machine, not {trimmed}"
        ));
    }
    path.into_os_string()
        .into_string()
        .map(Some)
        .map_err(|_| format!("cwd {trimmed} is not valid UTF-8 on this machine"))
}

#[cfg(test)]
mod tests {
    use super::requested_cwd_with_home;
    use std::path::Path;

    // goat2_engine_spawn_path: v1 expandHomePath with this host's home; relative refused.
    #[test]
    fn requested_cwd_expands_tilde_with_this_hosts_home_and_refuses_relative() {
        let home = if cfg!(windows) {
            Path::new(r"C:\Users\jun")
        } else {
            Path::new("/Users/jun")
        };
        let at =
            |raw: &str| requested_cwd_with_home(raw, Some(home)).map(Option::unwrap_or_default);
        let joined = |rest: &str| home.join(rest).to_str().unwrap().to_owned();
        assert_eq!(at("~").unwrap(), home.to_str().unwrap());
        assert_eq!(
            at(" ~/Developer/goat2_review ").unwrap(),
            joined("Developer/goat2_review")
        );
        assert_eq!(at("~//x").unwrap(), joined("x"));
        let absolute = if cfg!(windows) { r"C:\work" } else { "/work" };
        assert_eq!(at(absolute).unwrap(), absolute);
        for blank in ["", "   "] {
            assert_eq!(
                requested_cwd_with_home(blank, Some(home)),
                Ok(None),
                "{blank:?}"
            );
        }
        for relative in ["relative/repo", "~other/x", "./x"] {
            let error = at(relative).unwrap_err();
            assert!(error.contains("absolute"), "{relative}: {error}");
        }
        let error = requested_cwd_with_home("~/x", None).unwrap_err();
        assert!(error.contains("no home folder"), "{error}");
    }
}
