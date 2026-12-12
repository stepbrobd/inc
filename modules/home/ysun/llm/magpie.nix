{ config, lib, osConfig, pkgs, ... }:

let
  serve = pkgs.writeShellScript "magpie-serve" ''
    . ${osConfig.system.build.setEnvironment}
    unset __HM_SESS_VARS_SOURCED
    . ${config.home.sessionVariablesPackage}/etc/profile.d/hm-session-vars.sh
    exec ${lib.getExe pkgs.magpie} serve
  '';
in
lib.mkMerge [
  { home.packages = [ pkgs.magpie ]; }

  (lib.mkIf pkgs.stdenv.hostPlatform.isDarwin {
    launchd.agents.magpie = {
      enable = true;
      config = {
        ProgramArguments = [ "${serve}" ];
        RunAtLoad = true;
        KeepAlive.SuccessfulExit = false;
        StandardOutPath = "${config.home.homeDirectory}/Library/Logs/magpie.log";
        StandardErrorPath = "${config.home.homeDirectory}/Library/Logs/magpie.log";
      };
    };
  })

  (lib.mkIf pkgs.stdenv.hostPlatform.isLinux {
    systemd.user.services.magpie = {
      Unit.Description = "Magpie LLM gateway";
      Service.ExecStart = "${serve}";
      Service.Restart = "on-failure";
      Install.WantedBy = [ "default.target" ];
    };
  })

  {
    home.activation.magpie = lib.hm.dag.entryAfter [ "linkGeneration" ] (
      lib.concatMapAttrsStringSep "\n"
        (name: value: lib.hm.generators.mkImpureConfigMerger {
          inherit pkgs;
          format = "json";
          empty = "{}";
          mode = "600";
          jqOperation = "$dynamic * $static";
          path = "${config.xdg.configHome}/magpie/${name}.json";
          staticSettings = (pkgs.formats.json { }).generate "magpie-${name}.json" value;
        })
        {
          settings = {
            noAutoUpdate = true;
            noStats = true;
            noUsageStats = true;

            redact = true;
            redactModelOff = true;

            # inherit auto compact config
            agentContexts.claude."*" = config.programs.claude-code.settings.autoCompactWindow;

            sessionReads = {
              asked = true;

              agents = {
                agy = true;
                claude = true;
                omp = true;
                claude-desktop = false;
                opencode = false;
              };

              kept = {
                claude-desktop = true;
                opencode = true;
              };
            };
          };

          plugins.plugins = lib.map (p: { spec = "${p}"; }) (with pkgs.magpie.plugins; [
            agy-cli
          ]);
        }
    );
  }
]
