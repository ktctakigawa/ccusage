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
