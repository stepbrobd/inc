{ lib
, buildGoLatestModule
, fetchFromGitHub
, pkg-config
, libghostty-vt
}:

buildGoLatestModule {
  pname = "trex";
  version = "0-unstable-2026-12-03";

  src = fetchFromGitHub {
    owner = "resprit";
    repo = "trex";
    rev = "e9930544c2e1087b2664ac6bb48fb3bbd407a48b";
    hash = "sha256-+iwaIgDuLVH5cGaujhiBhEb8jl/3ZZacmt81AN2WK44=";
  };

  vendorHash = "sha256-6KF7KnzAbin+K/tJG7zvGEgFvAwSzQ12EDBt7cRo894=";

  subPackages = [ "cmd/trex" ];

  nativeBuildInputs = [ pkg-config ];
  buildInputs = [ libghostty-vt ];

  passthru = {
    autobump = true;
    autobumpArgs = [ "--version=branch" ];
  };

  meta = {
    description = "Terminal client for Rex with tmux configuration support";
    homepage = "https://github.com/resprit/trex";
    license = lib.licenses.mit;
    mainProgram = "trex";
    platforms = lib.platforms.linux ++ lib.platforms.darwin;
  };
}
