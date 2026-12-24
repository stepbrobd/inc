{
  perSystem = { lib, pkgs, ... }: {
    formatter = pkgs.writeShellScriptBin "formatter" ''
      pushd "$(${lib.getExe pkgs.git} rev-parse --show-toplevel)" > /dev/null
      set -euo pipefail
      shopt -s globstar

      sops="$(mktemp)"
      ${lib.getExe pkgs.nix} eval --json .#sops > "$sops"
      cat "$sops" > .sops.yaml

      ${lib.getExe pkgs.actionlint} -color
      ${lib.getExe pkgs.deno} fmt .
      ${lib.getExe pkgs.gitleaks} git --no-banner --pre-commit --staged --log-level warn
      ${lib.getExe pkgs.nixpkgs-fmt} .
      RUST_LOG=warn ${lib.getExe pkgs.taplo} format **/*.toml
      ${lib.getExe pkgs.zizmor} -qq --offline --fix=all .

      popd > /dev/null
    '';
  };
}
