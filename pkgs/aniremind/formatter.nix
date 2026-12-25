{ lib
, stdenv
, writeShellScriptBin
, cargo
, clippy
, git
, nixpkgs-fmt
, rustc
, rustfmt
, taplo
}:

writeShellScriptBin "formatter" ''
  export PATH="${lib.makeBinPath [
    cargo
    clippy
    nixpkgs-fmt
    rustc
    rustfmt
    stdenv.cc
    taplo
  ]}"

  set -euo pipefail
  shopt -s globstar

  pushd "$(${lib.getExe git} rev-parse --show-toplevel)/pkgs/aniremind" > /dev/null

  cargo clippy --quiet --all-targets --all-features --fix --allow-dirty -- -D warnings
  cargo fmt --all
  nixpkgs-fmt .
  RUST_LOG=warn taplo format

  popd > /dev/null
''
