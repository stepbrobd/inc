{ lib
, rustPlatform
, tailwindcss_4
, aws-lc
, pkg-config
, zstd
}:

rustPlatform.buildRustPackage {
  pname = "ysun";
  version = (lib.importTOML ./Cargo.toml).workspace.package.version;

  src = lib.fileset.toSource {
    root = ./.;
    fileset = lib.fileset.unions [
      (lib.fileset.fileFilter (file: file.name != "secrets.yaml") ./src)
      ./generator
      ./build.rs
      ./Cargo.toml
      ./Cargo.lock
      ./license.txt
    ];
  };

  cargoLock.lockFile = ./Cargo.lock;

  buildInputs = [ aws-lc zstd ];
  nativeBuildInputs = [ pkg-config tailwindcss_4 ];
  env.BUN_JSC_useJIT = "0";

  passthru.secrets = ./secrets.yaml;

  meta = {
    homepage = "https://ysun.co";
    license = lib.licenses.cc-by-nc-40;
    maintainers = with lib.maintainers; [ stepbrobd ];
    mainProgram = "ysun";
    platforms = lib.platforms.unix;
  };
}
