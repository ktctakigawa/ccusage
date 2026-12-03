use std::path::PathBuf;

use ccusage_adapter_common::dir_entries;
use ccusage_core::{Diagnostics, cli::environment::Environment};

use crate::{Result, cli::SharedArgs, debug_log};

pub(crate) const DEVIN_DB_ENV: &str = "CHISEL_SESSION_DB";
const XDG_DATA_HOME_ENV: &str = "XDG_DATA_HOME";

fn configured_db_path(environment: &Environment) -> Option<PathBuf> {
    environment
        .var_os(DEVIN_DB_ENV)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn default_db_path(environment: &Environment) -> Option<PathBuf> {
    #[cfg(windows)]
    let data_root = environment
        .var_os("APPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            crate::cli::home::home_dir_in(environment)
                .map(|home| home.join("AppData").join("Roaming"))
        });
    #[cfg(not(windows))]
    let data_root = environment
        .var_os(XDG_DATA_HOME_ENV)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            crate::cli::home::home_dir_in(environment).map(|home| home.join(".local").join("share"))
        });
    data_root.map(|root| root.join("devin").join("cli").join("sessions.db"))
}

// NOTE(2026-11-28): devin-switch (a per-account launcher) points XDG_DATA_HOME at
// ~/.local/share/devin-switch/<account>, so each account keeps its own sessions.db. The
// home-anchored default is collected even when XDG_DATA_HOME is set so that accounts using
// the default location are not dropped, and every variant directory is merged as well.
fn collect_db_paths(environment: &Environment, diagnostics: &Diagnostics) -> Vec<PathBuf> {
    let mut identities = std::collections::HashSet::new();
    let mut paths = Vec::new();
    let mut push = |path: PathBuf| {
        if path.is_file() && identities.insert(crate::cli::home::path_identity(&path)) {
            paths.push(path);
        }
    };
    if let Some(default) = default_db_path(environment) {
        push(default);
    }
    if let Some(home) = crate::cli::home::home_dir_in(environment) {
        let data = home.join(".local").join("share");
        push(data.join("devin").join("cli").join("sessions.db"));
        for (variant, _) in dir_entries(&data.join("devin-switch"), diagnostics) {
            push(variant.join("devin").join("cli").join("sessions.db"));
        }
    }
    paths
}

pub(super) fn db_paths(shared: &SharedArgs, diagnostics: &Diagnostics) -> Result<Vec<PathBuf>> {
    let environment = Environment::current();
    let discovered = collect_db_paths(&environment, diagnostics);
    if let Some(configured) = configured_db_path(&environment) {
        if configured.is_file() {
            // NOTE(2026-11-28): Devin CLI exports CHISEL_SESSION_DB into every session shell
            // pointing at the running instance's database, so treat the variable as an
            // override only when it names a database outside the discovered locations.
            let identity = crate::cli::home::path_identity(&configured);
            if discovered
                .iter()
                .any(|path| crate::cli::home::path_identity(path) == identity)
            {
                return Ok(discovered);
            }
            return Ok(vec![configured]);
        }
        debug_log(
            shared,
            format!(
                "Configured Devin CLI database is not a file: {}",
                configured.display()
            ),
        );
        return Ok(Vec::new());
    }
    Ok(discovered)
}

pub(crate) fn has_data() -> bool {
    let environment = Environment::current();
    match configured_db_path(&environment) {
        Some(configured) if configured.is_file() => true,
        Some(_) => false,
        None => !collect_db_paths(&environment, &Diagnostics::new("devin")).is_empty(),
    }
}

#[cfg(test)]
mod tests;
