{ lib, ... }:

{ config, pkgs, ... }:

{
  home.packages = [ pkgs.niks3 ];

  # shared with the niks3 server, encrypted to its hosts and every user device
  sops.secrets."niks3/niks3-api-token".sopsFile = ../../../nixos/niks3/secrets.yaml;

  home.sessionVariables = {
    # api.cache.ysun.co (upload api)
    NIKS3_SERVER_URL = "https://${lib.blueprint.services.niks3.domain}";
    NIKS3_AUTH_TOKEN_FILE = config.sops.secrets."niks3/niks3-api-token".path;
  };
}
