use ccusage_adapter_common::roots::RootsEnv;
use std::{collections::HashSet, path::PathBuf};

use ccusage_core::cli::environment::Environment;

use crate::Result;

pub(crate) const DEVIN_DATA_DIR: &str = "DEVIN_DATA_DIR";
#[cfg(not(windows))]
const XDG_DATA_HOME_ENV: &str = "XDG_DATA_HOME";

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

fn discover_databases(environment: &Environment) -> Vec<PathBuf> {
    let diagnostics = ccusage_core::Diagnostics::new("devin");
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
            ccusage_adapter_common::dir_entries(&dir, &diagnostics)
                .into_iter()
                .filter_map(|(path, kind)| kind.is_dir().then_some(path)),
        );
    }
    databases.sort();
    let mut seen = HashSet::new();
    databases.retain(|path| seen.insert(crate::cli::home::path_identity(path)));
    databases
}

pub(super) fn db_paths() -> Result<Vec<PathBuf>> {
    let Some(roots) = RootsEnv::List(DEVIN_DATA_DIR).configured() else {
        return Ok(discover_databases(&Environment::current()));
    };
    let mut seen = HashSet::new();
    let mut paths = Vec::new();
    for root in roots {
        let path = root.join("sessions.db");
        if !path.is_file() {
            return Err(ccusage_core::cli_error(format!(
                "Configured Devin CLI database is not a file: {}",
                path.display()
            )));
        }
        if seen.insert(crate::cli::home::path_identity(&path)) {
            paths.push(path);
        }
    }
    Ok(paths)
}

pub(crate) fn has_data() -> bool {
    db_paths().is_ok_and(|paths| !paths.is_empty())
}

#[cfg(test)]
mod tests;
