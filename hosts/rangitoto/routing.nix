{ lib, ... }:

let
  inherit (lib.blueprint.hosts.rangitoto) interface;

  local = {
    ipv4 = "10.152.44.55";
    ipv6 = "fc00:7000::3600:1";
  };

  peer = upstream: family: address: {
    from = upstream;
    # TODO: enable once moedove confirms the session
    disabled = true;
    source-address = local.${family};
    neighbor = { inherit address; as = 44324; };
  };
in
{
  networking.interfaces.${interface} = {
    ipv4.addresses = [{ address = local.ipv4; prefixLength = 24; }];
    ipv6.addresses = [{ address = local.ipv6; prefixLength = 64; }];
  };

  services.bird.settings.protocol.bgp = {
    moedove4 = peer "upstream4" "ipv4" "10.152.44.1";
    moedove6 = peer "upstream6" "ipv6" "fc00:7000::1";
  };
}
