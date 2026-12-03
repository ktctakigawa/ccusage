use ccusage_test_support::{Environment, fs_fixture};

use super::*;

fn isolated_env(
    configured: Option<std::ffi::OsString>,
    xdg_data_home: Option<std::ffi::OsString>,
) -> Environment {
    Environment::with_vars([
        (DEVIN_DATA_DIR, configured),
        ("XDG_DATA_HOME", xdg_data_home),
        ("HOME", None),
        ("USERPROFILE", None),
        ("HOMEDRIVE", None),
        ("HOMEPATH", None),
    ])
}

#[test]
fn configured_database_path_wins_over_xdg_default() {
    let fixture = fs_fixture!({
        "configured/sessions.db": "database",
        "xdg/devin/cli/sessions.db": "database",
    });
    isolated_env(
        Some(fixture.path("configured").into_os_string()),
        Some(fixture.path("xdg").into_os_string()),
    )
    .run(|| {
        assert_eq!(
            db_paths().unwrap(),
            vec![fixture.path("configured/sessions.db")]
        );
        assert!(has_data());
    });
}

#[cfg(not(windows))]
#[test]
fn xdg_data_home_supplies_the_default_database_directory() {
    let fixture = fs_fixture!({
        "xdg/devin/cli/sessions.db": "database",
    });
    isolated_env(None, Some(fixture.path("xdg").into_os_string())).run(|| {
        assert_eq!(
            db_paths().unwrap(),
            vec![fixture.path("xdg/devin/cli/sessions.db")]
        );
    });
}

#[cfg(not(windows))]
#[test]
fn relative_xdg_data_home_is_ignored() {
    let fixture = fs_fixture!({
        "home/.local/share/devin/cli/sessions.db": "database",
    });
    Environment::with_vars([
        (DEVIN_DATA_DIR, None),
        ("XDG_DATA_HOME", Some(std::ffi::OsString::from("relative"))),
        ("HOME", Some(fixture.path("home").into_os_string())),
        ("USERPROFILE", None),
        ("HOMEDRIVE", None),
        ("HOMEPATH", None),
    ])
    .run(|| {
        assert_eq!(
            db_paths().unwrap(),
            vec![fixture.path("home/.local/share/devin/cli/sessions.db")]
        );
    });
}

#[cfg(not(windows))]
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
            db_paths().unwrap(),
            vec![fixture.path("xdg/devin/cli/sessions.db")]
        );
    });
}

#[cfg(windows)]
#[test]
fn appdata_supplies_the_default_database_directory() {
    let fixture = fs_fixture!({"data/devin/cli/sessions.db": "database"});
    Environment::with_vars([
        (DEVIN_DATA_DIR, None),
        ("APPDATA", Some(fixture.path("data").into_os_string())),
    ])
    .run(|| {
        assert_eq!(
            db_paths().unwrap(),
            vec![fixture.path("data/devin/cli/sessions.db")]
        )
    });
}

#[test]
fn missing_configured_database_reports_its_path() {
    let fixture = fs_fixture!({});
    isolated_env(Some(fixture.path("absent.db").into_os_string()), None).run(|| {
        assert!(db_paths().unwrap_err().to_string().contains("absent.db"));
        assert!(!has_data());
    });
}
#[test]
fn discovers_multiple_devin_stores_and_ignores_unrelated_databases() {
    let fixture = fs_fixture!({
        "home/.local/share/profiles/account/devin/cli/sessions.db": "database",
        "home/.local/share/devin/cli/sessions.db": "database",
        "home/.local/share/unrelated/sessions.db": "database",
        "old.db": "database",
    });
    Environment::with_vars([
        (DEVIN_DATA_DIR, None),
        ("XDG_DATA_HOME", None),
        (
            "APPDATA",
            Some(fixture.path("home/.local/share").into_os_string()),
        ),
        ("HOME", Some(fixture.path("home").into_os_string())),
        (
            "CHISEL_SESSION_DB",
            Some(fixture.path("old.db").into_os_string()),
        ),
    ])
    .run(|| {
        assert_eq!(
            db_paths().unwrap(),
            vec![
                fixture.path("home/.local/share/devin/cli/sessions.db"),
                fixture.path("home/.local/share/profiles/account/devin/cli/sessions.db")
            ]
        )
    });
}
