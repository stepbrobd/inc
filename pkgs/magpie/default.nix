{ lib
, buildGoLatestModule
, fetchFromGitHub
, makeWrapper
, versionCheckHook
, bun
, callPackage
}:

let
  mkMagpiePlugin = callPackage ./plugin.nix { };
in
buildGoLatestModule (finalAttrs: {
  pname = "magpie";
  version = "0.1.6365";

  __structuredAttrs = true;

  src = fetchFromGitHub {
    owner = "yetone";
    repo = "magpie";
    tag = "v${finalAttrs.version}";
    hash = "sha256-+2AAzRGwQi+fbmN3Bg1R8R/D0SOK1ZkPNjOXMmrGnyM=";
  };

  vendorHash = "sha256-abIR7/UhljflfPlRyKOJRUlT2VRpG/ytAW1ADlv4GSU=";

  env.CGO_ENABLED = 0;
  tags = [ "nogui" "grpcnotrace" ];
  subPackages = [ "." ];

  ldflags = [
    "-s"
    "-X main.version=v${finalAttrs.version}"
  ];

  nativeBuildInputs = [ makeWrapper ];

  postInstall = ''
    wrapProgram $out/bin/magpie \
      --set MAGPIE_BUN ${lib.getExe bun} \
      --set MAGPIE_NO_STATS 1 \
      --set MAGPIE_PARTNERS off
  '';

  doCheck = false;
  doInstallCheck = true;
  nativeInstallCheckInputs = [ versionCheckHook ];

  passthru = {
    autobump = true;
    plugins = lib.genAttrs (lib.childDirsWithDefault ./plugins) (
      id: callPackage ./plugins/${id} { inherit mkMagpiePlugin; }
    );
  };

  meta = {
    description = "Local gateway that pools model subscriptions for coding agents";
    homepage = "https://github.com/yetone/magpie";
    changelog = "https://github.com/yetone/magpie/releases/tag/${finalAttrs.src.tag}";
    license = lib.licenses.mit;
    mainProgram = "magpie";
    platforms = lib.platforms.linux ++ lib.platforms.darwin;
  };
})
