{ pkgsPrev, fetchFromGitHub }:

# TODO: drop when nixpkgs#606347 lands and builds on darwin
pkgsPrev.libghostty-vt.overrideAttrs (final: prev: {
  version = "1.1.0";

  src = fetchFromGitHub {
    owner = "ghostty-org";
    repo = "ghostty";
    tag = "vt-${final.version}";
    hash = "sha256-hRDIEARWdJJ46XNc8NIYT7jVFsB8dL/Vsye8zNywfoc=";
  };

  postPatch = prev.postPatch + ''
    sed -i -E '1!s#/(usr/)?bin/##g' src/build/libsystem_override.sh
  '';
})
