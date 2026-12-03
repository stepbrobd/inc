{ lib, ... }:

{ config, ... }:

let
  inherit (lib) mkIf toString;

  hasTag = lib.hasTag config.networking.hostName;
  inherit (lib.blueprint.services.plausible) domain;
in
{
  config = lib.mkMerge [
    (mkIf (hasTag "plausible") {
      services.plausible.enable = lib.mkDefault true;
    })
    (mkIf config.services.plausible.enable {
      services.caddy.enable = true;

      sops.secrets."plausible/smtp".sopsFile = ./secrets.yaml;
      sops.secrets."plausible/keybase".sopsFile = ./secrets.yaml;
      sops.secrets."plausible/environment".sopsFile = ./secrets.yaml;
      sops.secrets."plausible/oidc".sopsFile = ./secrets.yaml;
      systemd.services.plausible.serviceConfig = {
        EnvironmentFile = [ config.sops.secrets."plausible/environment".path ];
        LoadCredential = [ "OIDC_CLIENT_SECRET:${config.sops.secrets."plausible/oidc".path}" ];
        CapabilityBoundingSet = "";
        PrivateDevices = true;
      };

      # login through kanidm only (oidc from pkgs/plausible)
      systemd.services.plausible.environment = {
        # plausible read setting from file of its name in CONFIG_DIR before environment
        CONFIG_DIR = "%d";
        OIDC_ISSUER = "https://${lib.blueprint.services.kanidm.domain}/oauth2/openid/plausible";
        OIDC_CLIENT_ID = "plausible";
        DISABLE_PASSWORD_LOGIN = "true";
      };

      services.restic.backups.s3 = with config.services.plausible.database; lib.mkIf (hasTag "backup") {
        postgresql = [ postgres.dbname ];
        # events are in the database url names
        clickhouse = [ (lib.last (lib.splitString "/" clickhouse.url)) ];
      };

      systemd.services.clickhouse.serviceConfig = mkIf config.services.clickhouse.enable {
        CapabilityBoundingSet = "CAP_SYS_NICE";
        NoNewPrivileges = true;
        PrivateTmp = true;
        ProtectSystem = "strict";
      };

      # clickhouse eats massive amount of disk space; disable its log tables to
      # save space (the plausible module enables services.clickhouse for us).
      # https://github.com/plausible/hosting/tree/master/clickhouse
      # https://github.com/NixOS/nixpkgs/issues/196935
      # https://github.com/NixOS/nixpkgs/issues/245024
      services.clickhouse.extraServerConfig = ''
        <clickhouse>
          <logger>
            <level>warning</level>
            <console>true</console>
          </logger>
          <query_thread_log remove="remove"/>
          <query_log remove="remove"/>
          <text_log remove="remove"/>
          <trace_log remove="remove"/>
          <metric_log remove="remove"/>
          <asynchronous_metric_log remove="remove"/>
          <session_log remove="remove"/>
          <part_log remove="remove"/>
        </clickhouse>
      '';

      services.clickhouse.extraUsersConfig = ''
        <clickhouse>
          <profiles><default>
            <log_queries>0</log_queries>
            <log_query_threads>0</log_query_threads>
          </default></profiles>
        </clickhouse>
      '';

      services.plausible = {
        mail = {
          email = "noc@stepbrobd.com";
          smtp = {
            enableSSL = true;
            hostAddr = "smtp.purelymail.com";
            hostPort = 465;
            passwordFile = config.sops.secrets."plausible/smtp".path;
            user = "ysun@stepbrobd.com";
          };
        };

        server = {
          baseUrl = "https://${domain}";
          disableRegistration = true;
          listenAddress = "::1";
          port = 20069;
          secretKeybaseFile = config.sops.secrets."plausible/keybase".path;
        };
      };

      services.caddy = {
        virtualHosts.${domain} = {
          extraConfig = with config.services.plausible.server; ''
            import common
            reverse_proxy [${toString listenAddress}]:${toString port} {
              header_up X-Real-IP {client_ip}
            }
          '';
        };
      };
    })
  ];
}
