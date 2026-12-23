{ lib
, buildGoLatestModule
, fetchFromGitHub
, installShellFiles
, versionCheckHook
, git
}:

buildGoLatestModule (finalAttrs: {
  pname = "miroir";
  version = "2026.1223.0";

  __structuredAttrs = true;

  src = fetchFromGitHub {
    owner = "stepbrobd";
    repo = "miroir";
    tag = "v${finalAttrs.version}";
    hash = "sha256-B03WOdxGtyNCscy6vJRqTmQ6HTsj/kZFUSiDRv/55xY=";
  };

  vendorHash = "sha256-U7FWRbOnRcyWFWIrcAdGDs9OgA1b6JYAUc5YzHNl3ro=";

  subPackages = [ "cmd/miroir" ];

  ldflags = [
    "-s"
    "-X main.version=${finalAttrs.version}"
  ];

  nativeBuildInputs = [ installShellFiles ];

  nativeCheckInputs = [ git ];

  postInstall = ''
    for shell in bash zsh fish; do
      installShellCompletion --cmd miroir --$shell <("$out/bin/miroir" completion "$shell")
    done
  '';

  doInstallCheck = true;
  nativeInstallCheckInputs = [ versionCheckHook ];

  passthru.autobump = true;

  meta = {
    description = "Repo manager wannabe?";
    homepage = "https://github.com/stepbrobd/miroir";
    changelog = "https://github.com/stepbrobd/miroir/releases/tag/${finalAttrs.src.tag}";
    license = lib.licenses.mit;
    maintainers = with lib.maintainers; [ stepbrobd ];
    mainProgram = "miroir";
  };
})
