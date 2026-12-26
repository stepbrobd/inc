{ lib
, stdenv
, rustPlatform
, installShellFiles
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

  nativeBuildInputs = [ installShellFiles makeWrapper ];
  nativeCheckInputs = [ git gitleaks openssh ];

  useNextest = true;

  # a systemd user unit has no ssh on PATH, and as a suffix the system's own still wins
  postInstall = lib.optionalString (stdenv.buildPlatform.canExecute stdenv.hostPlatform) ''
    installShellCompletion --cmd cahier \
      --bash <($out/bin/cahier completions bash) \
      --fish <($out/bin/cahier completions fish) \
      --nushell <($out/bin/cahier completions nushell) \
      --zsh <($out/bin/cahier completions zsh)
  '' + ''
    wrapProgram $out/bin/cahier \
      --prefix PATH : ${lib.makeBinPath [ git gitleaks ]} \
      --suffix PATH : ${lib.makeBinPath [ openssh ]}
  '';

  meta = {
    mainProgram = "cahier";
    platforms = lib.platforms.unix;
  };
}
