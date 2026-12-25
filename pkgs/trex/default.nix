{ lib
, buildGoLatestModule
, fetchFromGitHub
, pkg-config
, libghostty-vt
, versionCheckHook
}:

buildGoLatestModule (finalAttrs: {
  pname = "trex";
  version = "2026.1225.0";

  __structuredAttrs = true;
  __darwinAllowLocalNetworking = true;

  src = fetchFromGitHub {
    owner = "stepbrobd";
    repo = "trex";
    tag = "v${finalAttrs.version}";
    hash = "sha256-pNF61Dau2k/TYpNIRdmZ58WnH8QE60i+fcvQ3fP3Zuw=";
  };

  vendorHash = "sha256-VoeDggMqMv+y7RqpM8uVFTOAhOCX6jwk3PUug41beuI=";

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
