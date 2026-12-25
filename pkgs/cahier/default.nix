{ lib
, rustPlatform
, makeWrapper
, git
, gitleaks
, openssh
}:

rustPlatform.buildRustPackage {
  pname = "cahier";
  version = (lib.importTOML ./Cargo.toml).package.version;

  src = lib.fileset.toSource {
    root = ./.;
    fileset = lib.fileset.unions [
      ./examples
      ./src
      ./tests
      ./Cargo.toml
      ./Cargo.lock
    ];
  };

  cargoLock.lockFile = ./Cargo.lock;

  nativeBuildInputs = [ makeWrapper ];
  nativeCheckInputs = [ git gitleaks openssh ];

  useNextest = true;

  # a systemd user unit has no ssh on PATH, and as a suffix the system's own still wins
  postInstall = ''
    wrapProgram $out/bin/cahier \
      --prefix PATH : ${lib.makeBinPath [ git gitleaks ]} \
      --suffix PATH : ${lib.makeBinPath [ openssh ]}
  '';

  meta = {
    mainProgram = "cahier";
    platforms = lib.platforms.unix;
  };
}
