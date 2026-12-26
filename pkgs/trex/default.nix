{ lib
, buildGoLatestModule
, fetchFromGitHub
, pkg-config
, libghostty-vt
, versionCheckHook
}:

buildGoLatestModule (finalAttrs: {
  pname = "trex";
  version = "2026.1226.1";

  __structuredAttrs = true;
  __darwinAllowLocalNetworking = true;

  src = fetchFromGitHub {
    owner = "stepbrobd";
    repo = "trex";
    tag = "v${finalAttrs.version}";
    hash = "sha256-zA/cRusYin6pPP1D2+3Sbxc5DbFp88T7s7IfEe9oiW4=";
  };

  vendorHash = "sha256-v2vDt1RLfRhSmTEbUAR6jNIOaFKMIe5sD7CVsxfyp5M=";

  subPackages = [ "cmd/trex" ];

  nativeBuildInputs = [ pkg-config ];
  buildInputs = [ libghostty-vt ];

  ldflags = [
    "-s"
    "-X main.version=${finalAttrs.version}"
  ];

  doInstallCheck = true;
  nativeInstallCheckInputs = [ versionCheckHook ];

  passthru.autobump = true;

  meta = {
    description = "Terminal client for Rex";
    homepage = "https://github.com/stepbrobd/trex";
    changelog = "https://github.com/stepbrobd/trex/releases/tag/${finalAttrs.src.tag}";
    license = lib.licenses.mit;
    maintainers = with lib.maintainers; [ stepbrobd ];
    mainProgram = "trex";
    platforms = lib.platforms.linux ++ lib.platforms.darwin;
  };
})
