{ config, lib, ... }:

{
  home.sessionVariables = {
    AGY_CLI_DISABLE_AUTO_UPDATE = "true";
    AGY_PATH = lib.getExe config.programs.antigravity-cli.package;
  };

  programs.antigravity-cli = {
    enable = true;
    mutableSettings = true;

    context.AGENTS = ./context.md;

    settings = {
      agentMode = "accept-edits";
      toolPermission = "always-proceed";
      artifactReviewPolicy = "always-proceed";
      enableTerminalSandbox = false;
      allowNonWorkspaceAccess = true;

      colorScheme = "terminal";
      altScreenMode = "always";
      editorMode = "vim";
      vimInsertFirst = true;
      verbosity = "high";
      notifications = true;
      useTerminalCursor = true;
      showTips = false;
      showFeedbackSurvey = false;
    };
  };
}
