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
mod tests {
    use ccusage_test_support::{Environment, fs_fixture};

    use super::*;

    fn shared() -> SharedArgs {
        SharedArgs {
            debug: true,
            ..SharedArgs::default()
        }
    }

    fn isolated_env(
        configured: Option<std::ffi::OsString>,
        xdg_data_home: Option<std::ffi::OsString>,
    ) -> Environment {
        Environment::with_vars([
            (DEVIN_DB_ENV, configured),
            (XDG_DATA_HOME_ENV, xdg_data_home),
            ("HOME", None),
            ("USERPROFILE", None),
            ("HOMEDRIVE", None),
            ("HOMEPATH", None),
        ])
    }

    #[test]
    fn configured_database_path_wins_over_xdg_default() {
        let fixture = fs_fixture!({
            "configured.db": "database",
            "xdg/devin/cli/sessions.db": "database",
        });
        isolated_env(
            Some(fixture.path("configured.db").into_os_string()),
            Some(fixture.path("xdg").into_os_string()),
        )
        .run(|| {
            assert_eq!(
                db_paths(&shared(), &Diagnostics::new("devin")).unwrap(),
                vec![fixture.path("configured.db")]
            );
            assert!(has_data());
        });
    }

    #[test]
    fn xdg_data_home_supplies_the_default_database_directory() {
        let fixture = fs_fixture!({
            "xdg/devin/cli/sessions.db": "database",
        });
        isolated_env(None, Some(fixture.path("xdg").into_os_string())).run(|| {
            assert_eq!(
                db_paths(&shared(), &Diagnostics::new("devin")).unwrap(),
                vec![fixture.path("xdg/devin/cli/sessions.db")]
            );
        });
    }

    #[test]
    fn relative_xdg_data_home_is_ignored() {
        let fixture = fs_fixture!({
            "home/.local/share/devin/cli/sessions.db": "database",
        });
        Environment::with_vars([
            (DEVIN_DB_ENV, None),
            (
                XDG_DATA_HOME_ENV,
                Some(std::ffi::OsString::from("relative")),
            ),
            ("HOME", Some(fixture.path("home").into_os_string())),
            ("USERPROFILE", None),
            ("HOMEDRIVE", None),
            ("HOMEPATH", None),
        ])
        .run(|| {
            assert_eq!(
                db_paths(&shared(), &Diagnostics::new("devin")).unwrap(),
                vec![fixture.path("home/.local/share/devin/cli/sessions.db")]
            );
        });
    }

    #[test]
    fn empty_configured_path_uses_the_default() {
        let fixture = fs_fixture!({
            "xdg/devin/cli/sessions.db": "database",
        });
        isolated_env(
            Some(std::ffi::OsString::new()),
            Some(fixture.path("xdg").into_os_string()),
        )
        .run(|| {
            assert_eq!(
                db_paths(&shared(), &Diagnostics::new("devin")).unwrap(),
                vec![fixture.path("xdg/devin/cli/sessions.db")]
            );
        });
    }

    #[test]
    fn missing_configured_database_yields_no_paths() {
        let fixture = fs_fixture!({});
        isolated_env(Some(fixture.path("absent.db").into_os_string()), None).run(|| {
            assert!(
                db_paths(&shared(), &Diagnostics::new("devin"))
                    .unwrap()
                    .is_empty()
            );
            assert!(!has_data());
        });
    }

    fn home_env(home: &std::path::Path, xdg_data_home: Option<std::ffi::OsString>) -> Environment {
        Environment::with_vars([
            (DEVIN_DB_ENV, None),
            (XDG_DATA_HOME_ENV, xdg_data_home),
            ("HOME", Some(home.as_os_str().to_os_string())),
            ("USERPROFILE", None),
            ("HOMEDRIVE", None),
            ("HOMEPATH", None),
        ])
    }

    #[test]
    fn discovers_devin_switch_variant_databases_alongside_the_default() {
        let fixture = fs_fixture!({
            "home/.local/share/devin/cli/sessions.db": "database",
            "home/.local/share/devin-switch/max/devin/cli/sessions.db": "database",
            "home/.local/share/devin-switch/extra/devin/cli/sessions.db": "database",
            "home/.local/share/devin-switch/empty/.keep": "placeholder",
        });
        home_env(&fixture.path("home"), None).run(|| {
            assert_eq!(
                db_paths(&shared(), &Diagnostics::new("devin")).unwrap(),
                vec![
                    fixture.path("home/.local/share/devin/cli/sessions.db"),
                    fixture.path("home/.local/share/devin-switch/extra/devin/cli/sessions.db"),
                    fixture.path("home/.local/share/devin-switch/max/devin/cli/sessions.db"),
                ]
            );
            assert!(has_data());
        });
    }

    #[test]
    fn xdg_data_home_inside_a_variant_lists_each_database_once() {
        let fixture = fs_fixture!({
            "home/.local/share/devin/cli/sessions.db": "database",
            "home/.local/share/devin-switch/max/devin/cli/sessions.db": "database",
        });
        home_env(
            &fixture.path("home"),
            Some(
                fixture
                    .path("home/.local/share/devin-switch/max")
                    .into_os_string(),
            ),
        )
        .run(|| {
            assert_eq!(
                db_paths(&shared(), &Diagnostics::new("devin")).unwrap(),
                vec![
                    fixture.path("home/.local/share/devin-switch/max/devin/cli/sessions.db"),
                    fixture.path("home/.local/share/devin/cli/sessions.db"),
                ]
            );
        });
    }

    #[test]
    fn configured_database_path_excludes_discovered_databases() {
        let fixture = fs_fixture!({
            "configured.db": "database",
            "home/.local/share/devin/cli/sessions.db": "database",
            "home/.local/share/devin-switch/max/devin/cli/sessions.db": "database",
        });
        Environment::with_vars([
            (
                DEVIN_DB_ENV,
                Some(fixture.path("configured.db").into_os_string()),
            ),
            (XDG_DATA_HOME_ENV, None),
            ("HOME", Some(fixture.path("home").into_os_string())),
            ("USERPROFILE", None),
            ("HOMEDRIVE", None),
            ("HOMEPATH", None),
        ])
        .run(|| {
            assert_eq!(
                db_paths(&shared(), &Diagnostics::new("devin")).unwrap(),
                vec![fixture.path("configured.db")]
            );
        });
    }

    #[test]
    fn configured_path_naming_a_discovered_database_still_merges_all_databases() {
        let fixture = fs_fixture!({
            "home/.local/share/devin/cli/sessions.db": "database",
            "home/.local/share/devin-switch/max/devin/cli/sessions.db": "database",
        });
        Environment::with_vars([
            (
                DEVIN_DB_ENV,
                Some(
                    fixture
                        .path("home/.local/share/devin-switch/max/devin/cli/sessions.db")
                        .into_os_string(),
                ),
            ),
            (
                XDG_DATA_HOME_ENV,
                Some(
                    fixture
                        .path("home/.local/share/devin-switch/max")
                        .into_os_string(),
                ),
            ),
            ("HOME", Some(fixture.path("home").into_os_string())),
            ("USERPROFILE", None),
            ("HOMEDRIVE", None),
            ("HOMEPATH", None),
        ])
        .run(|| {
            assert_eq!(
                db_paths(&shared(), &Diagnostics::new("devin")).unwrap(),
                vec![
                    fixture.path("home/.local/share/devin-switch/max/devin/cli/sessions.db"),
                    fixture.path("home/.local/share/devin/cli/sessions.db"),
                ]
            );
        });
    }
}
