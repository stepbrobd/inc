use std::path::Path;

#[test]
fn cli() {
    // a path makes a missing binary fail the build, an unresolved name would skip every case
    trycmd::TestCases::new()
        .register_bin("cahier", Path::new(env!("CARGO_BIN_EXE_cahier")))
        .case("tests/cli/*.toml");
}
