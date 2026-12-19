{
  programs.codex = {
    enable = true;
    mutableSettings = true;

    context = ./context.md;

    settings = {
      check_for_update_on_startup = false;
      model_reasoning_effort = "xhigh";
      agents.max_concurrent_threads_per_session = 25;

      approval_policy = "never";
      sandbox_mode = "danger-full-access";

      analytics.enabled = false;
      feedback.enabled = false;
      otel.metrics_exporter = "none";

      memories = {
        use_memories = false;
        generate_memories = false;
      };

      tui = {
        alternate_screen = "always";
        fullscreen_transcript = true;
        vim_mode_default = true;
        collapse_turn_details = false;
        notifications = true;
        auto_recap = false;
        show_tooltips = false;
      };
    };
  };
}
