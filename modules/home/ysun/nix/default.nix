{ config, ... }:

{
  sops.secrets."nix.conf/access-tokens" = { mode = "0400"; sopsFile = ./secrets.yaml; };

  nix.extraOptions = "!include ${config.sops.secrets."nix.conf/access-tokens".path}";
}
