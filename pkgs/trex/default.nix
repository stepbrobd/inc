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
    rev = "e1dda412d90ecd91c011e301c97f47cd8001badf";
    hash = "sha256-lX6tH8pxjy/tt0WHhZTaP6IalCABgt1cK6VkQ6ZmE60=";
  };

  vendorHash = "sha256-3mBZpqUvgeWmDmcttX9jFezaJyTn3QAyJ49JbtJX9yY=";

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
