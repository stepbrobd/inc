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
  {
    home.packages = [ pkgs.magpie ];
    home.sessionVariables.MAGPIE_BUN = lib.getExe pkgs.bun;
  }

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
      Unit.Description = "magpie gateway";
      Service.ExecStart = "${serve}";
      Service.Restart = "on-failure";
      Install.WantedBy = [ "default.target" ];
    };
  })
]
