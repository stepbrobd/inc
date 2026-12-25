{ lib
, buildGoLatestModule
, fetchFromGitHub
, pkg-config
, libghostty-vt
}:

buildGoLatestModule {
  pname = "trex";
  version = "0-unstable-2026-12-25";

  src = fetchFromGitHub {
    owner = "stepbrobd";
    repo = "trex";
    rev = "b60c6d1699b14cfa8b090bd7423b5734a4ad90e1";
    hash = "sha256-pQPs33RUrpMNExvcgSsU+5rDWHQEr979iUxmZQmzEc4=";
  };

  vendorHash = "sha256-7Aj7/MjmG/4SN1UoeqKAKWStBB9bb9mbATjFLZP/AKE=";

  subPackages = [ "cmd/trex" ];

  nativeBuildInputs = [ pkg-config ];
  buildInputs = [ libghostty-vt ];

  passthru = {
    autobump = true;
    autobumpArgs = [ "--version=branch" ];
  };

  meta = {
    description = "Terminal client for Rex with tmux configuration support";
    homepage = "https://github.com/stepbrobd/trex";
    license = lib.licenses.mit;
    mainProgram = "trex";
    platforms = lib.platforms.linux ++ lib.platforms.darwin;
  };
}
