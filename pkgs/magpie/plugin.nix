{ lib
, stdenvNoCC
, fetchurl
, writeShellApplication
, coreutils
, curl
, git
, gnused
, jq
}:

{ id
, package
, version
, hash
, meta ? { }
}:

let
  updater = writeShellApplication {
    name = "magpie-plugin-updater";
    text = lib.readFile ./plugin.sh;
    runtimeInputs = [
      coreutils
      curl
      git
      gnused
      jq
    ];
  };
in
stdenvNoCC.mkDerivation {
  pname = "magpie-plugin-${id}";
  inherit version;

  src = fetchurl {
    url = "https://raw.githubusercontent.com/magpie-community/plugins/dist/tgz/${lib.replaceStrings [ "@" "/" ] [ "" "-" ] package}-${version}.tgz";
    inherit hash;
  };

  dontConfigure = true;
  dontBuild = true;

  installPhase = ''
    runHook preInstall
    cp -r . $out
    runHook postInstall
  '';

  passthru = {
    autobump = true;
    inherit updater;
    updateScript = [
      (lib.getExe updater)
      "pkgs/magpie/plugins/${id}/default.nix"
      package
    ];
  };

  meta = {
    homepage = "https://github.com/magpie-community/plugins/tree/main/packages/${id}";
    license = lib.licenses.mit;
    platforms = lib.platforms.linux ++ lib.platforms.darwin;
  } // meta;
}
