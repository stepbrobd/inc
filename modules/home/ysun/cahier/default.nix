{ config, lib, pkgs, ... }:

let
  root = "${config.home.homeDirectory}/Projects/cahier";
  args = [ (lib.getExe pkgs.cahier) "sync" "--mirror" "--quiet" ];
in
lib.mkMerge [
  { home.packages = [ pkgs.cahier ]; }

  (lib.mkIf pkgs.stdenv.hostPlatform.isDarwin {
    launchd.agents.cahier = {
      enable = true;
      config = {
        ProgramArguments = args;
        StartInterval = 900;
        StandardOutPath = "${config.home.homeDirectory}/Library/Logs/cahier.log";
        StandardErrorPath = "${config.home.homeDirectory}/Library/Logs/cahier.log";
      };
    };
  })

  (lib.mkIf pkgs.stdenv.hostPlatform.isLinux {
    systemd.user.services.cahier = {
      Unit.Description = "Sync cahier";
      Unit.ConditionPathExists = "${root}/.git";
      Service.Type = "oneshot";
      Service.ExecStart = lib.escapeShellArgs args;
    };
    systemd.user.timers.cahier = {
      Unit.Description = "Sync cahier";
      Timer.OnBootSec = "2min";
      Timer.OnUnitActiveSec = "15min";
      Install.WantedBy = [ "timers.target" ];
    };
  })
]
