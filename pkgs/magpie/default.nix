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
  version = "0.1.8259";

  __structuredAttrs = true;

  src = fetchFromGitHub {
    owner = "yetone";
    repo = "magpie";
    tag = "v${finalAttrs.version}";
    hash = "sha256-6j3+qzJ5/dMQIuA4ExkUsGW2nr/t6UcfAbzG/vQm81A=";
  };

  vendorHash = "sha256-DFFpEFMM9EaScbjF5gpa5zxn/Bco/IXdcxU1apMoN1s=";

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
