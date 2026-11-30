{ pkgsPrev, lib }:

pkgsPrev.plausible.overrideAttrs (prev: {
  patches = (prev.patches or [ ]) ++ [
    # nixpkgs clickhouse is x86-64-v1 without vectorscan causing multiMatch* to fail
    ./0001-stats-match-page-patterns-with-re2-instead-of-vector.patch
    ./0002-auth-add-OpenID-Connect-login.patch
    ./0003-auth-add-DISABLE_PASSWORD_LOGIN.patch
  ];

  prePatch = ''
    substituteInPlace lib/plausible_web/templates/layout/app.html.heex \
      --replace-fail '</head>' '<script defer data-domain="${lib.blueprint.services.plausible.domain}" src="/js/script.file-downloads.hash.outbound-links.js"></script></head>'
  '';
})
