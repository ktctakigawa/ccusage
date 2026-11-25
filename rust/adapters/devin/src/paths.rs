use std::path::PathBuf;

use ccusage_core::cli::environment::Environment;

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

pub(super) fn db_paths(shared: &SharedArgs) -> Result<Vec<PathBuf>> {
    let environment = Environment::current();
    let configured = configured_db_path(&environment).is_some();
    let Some(db_path) = configured_db_path(&environment).or_else(|| default_db_path(&environment))
    else {
        return Ok(Vec::new());
    };
    if db_path.is_file() {
        return Ok(vec![db_path]);
    }
    if configured {
        debug_log(
            shared,
            format!(
                "Configured Devin CLI database is not a file: {}",
                db_path.display()
            ),
        );
    }
    Ok(Vec::new())
}

pub(crate) fn has_data() -> bool {
    let environment = Environment::current();
    configured_db_path(&environment)
        .or_else(|| default_db_path(&environment))
        .is_some_and(|path| path.is_file())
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
                db_paths(&shared()).unwrap(),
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
                db_paths(&shared()).unwrap(),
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
                db_paths(&shared()).unwrap(),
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
                db_paths(&shared()).unwrap(),
                vec![fixture.path("xdg/devin/cli/sessions.db")]
            );
        });
    }

    #[test]
    fn missing_configured_database_yields_no_paths() {
        let fixture = fs_fixture!({});
        isolated_env(Some(fixture.path("absent.db").into_os_string()), None).run(|| {
            assert!(db_paths(&shared()).unwrap().is_empty());
            assert!(!has_data());
        });
    }
}
