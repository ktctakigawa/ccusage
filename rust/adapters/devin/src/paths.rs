use std::{collections::HashSet, path::PathBuf};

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

fn data_roots(environment: &Environment) -> Vec<PathBuf> {
    #[cfg(windows)]
    let data_roots = environment
        .var_os("APPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            crate::cli::home::home_dir_in(environment)
                .map(|home| home.join("AppData").join("Roaming"))
        })
        .into_iter()
        .collect();
    #[cfg(not(windows))]
    let data_roots = environment
        .var_os(XDG_DATA_HOME_ENV)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .into_iter()
        .chain(
            crate::cli::home::home_dir_in(environment)
                .map(|home| home.join(".local").join("share")),
        )
        .collect();
    data_roots
}

fn collect_db_paths(environment: &Environment, diagnostics: &Diagnostics) -> Vec<PathBuf> {
    let mut pending = data_roots(environment);
    let mut visited = HashSet::new();
    let mut databases = Vec::new();
    while let Some(dir) = pending.pop() {
        if !visited.insert(crate::cli::home::path_identity(&dir)) {
            continue;
        }
        if dir.ends_with("devin/cli") {
            let db = dir.join("sessions.db");
            if db.is_file() {
                databases.push(db);
            }
            continue;
        }
        pending.extend(
            ccusage_adapter_common::dir_entries(&dir, diagnostics)
                .into_iter()
                .filter_map(|(path, kind)| kind.is_dir().then_some(path)),
        );
    }
    databases.sort();
    let mut seen = HashSet::new();
    databases.retain(|path| seen.insert(crate::cli::home::path_identity(path)));
    databases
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
