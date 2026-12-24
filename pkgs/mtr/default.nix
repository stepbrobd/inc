{ lib, pkgsPrev, fetchpatch2 }:

# TODO: drop when nixpkgs#606959 lands
pkgsPrev.mtr.overrideAttrs (prev: lib.optionalAttrs pkgsPrev.stdenv.hostPlatform.isDarwin {
  patches = (prev.patches or [ ]) ++ [
    (fetchpatch2 {
      url = "https://github.com/traviscross/mtr/commit/81fded1cf449af7f53ea537904dc13c520df8bd4.patch";
      hash = "sha256-1GlmoB8wLAZ2Awl1RQXQVoRMdv3nfyO3C85uXhT/jLQ=";
    })
  ];
})
