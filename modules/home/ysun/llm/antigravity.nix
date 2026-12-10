{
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
