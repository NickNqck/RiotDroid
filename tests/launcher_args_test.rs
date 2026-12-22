use riotdroid::launcher::args::{parse, Args};
use std::ffi::OsString;

fn read(args: &[&str]) -> Args {
    parse(args.iter().map(OsString::from))
}

fn window(name: &str) -> Args {
    Args::Window(Some(name.to_string()))
}

#[test]
fn nothing_opens_the_window_alone() {
    assert_eq!(read(&[]), Args::Window(None));
}

#[test]
fn account_is_read_in_both_forms() {
    assert_eq!(read(&["--compte", "Mon Smurf"]), window("Mon Smurf"));
    assert_eq!(read(&["--compte=Élise"]), window("Élise"));
    // Un nom peut commencer par « - » ou contenir « = ».
    assert_eq!(read(&["--compte", "-x"]), window("-x"));
    assert_eq!(read(&["--compte=-x"]), window("-x"));
    assert_eq!(read(&["--compte=a=b"]), window("a=b"));
}

#[test]
fn account_without_a_name_is_no_account() {
    assert_eq!(read(&["--compte"]), Args::Window(None));
    assert_eq!(read(&["--compte="]), Args::Window(None));
    assert_eq!(read(&["--compte", ""]), Args::Window(None));
}

#[test]
fn version_wins() {
    assert_eq!(read(&["--version"]), Args::Version);
    assert_eq!(read(&["--compte", "Test", "--version"]), Args::Version);
}

#[test]
fn the_rest_is_ignored() {
    assert_eq!(read(&["run", "--inconnu", "/x"]), Args::Window(None));
    assert_eq!(
        read(&["--inconnu", "--compte", "Test", "fin"]),
        window("Test")
    );
    assert_eq!(read(&["--comptes=Test"]), Args::Window(None));
}
