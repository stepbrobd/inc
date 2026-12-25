{ inputs, lib, ... }:

{ config, osConfig, pkgs, ... }:

{
  imports = [ inputs.rex.homeManagerModules.default ];

  config = lib.mkMerge [
    {
      home.packages = [ pkgs.trex ];

      programs.rex.enable = true;
    }

    (lib.mkIf pkgs.stdenv.hostPlatform.isDarwin {
      # force inherit server environment
      xdg.dataFile."rex-server/serve".source = pkgs.writeShellScript "rex-serve" ''
        . ${osConfig.system.build.setEnvironment}
        unset __HM_SESS_VARS_SOURCED
        . ${config.home.sessionVariablesPackage}/etc/profile.d/hm-session-vars.sh
        export TERMINFO_DIRS=${config.services.rex.package}/share/terminfo: GODEBUG=
        exec ${lib.getExe config.services.rex.package} server run
      '';

      launchd.agents.rex = {
        enable = true;
        config = {
          ProgramArguments = [ "${config.xdg.dataHome}/rex-server/serve" ];
          RunAtLoad = true;
          KeepAlive.SuccessfulExit = false;
          StandardOutPath = "${config.home.homeDirectory}/Library/Logs/rex.log";
          StandardErrorPath = "${config.home.homeDirectory}/Library/Logs/rex.log";
        };
      };
    })

    (lib.mkIf pkgs.stdenv.hostPlatform.isLinux {
      services.rex.enable = true;
    })
  ];
}
