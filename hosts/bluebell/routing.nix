{ config, lib, ... }:

let
  inherit (config.services.bird.settings.protocol) static;

  # kent ix port
  # NOTE: dont run dhcp or send RA
  interface = "ens4";

  # https://ixpm.kent.exchange/customer/details
  local = {
    ipv4 = "185.0.24.141";
    ipv6 = "2001:7f8:aa::141";
  };

  transit = {
    ipv4 = "185.0.24.195";
    ipv6 = "2001:7f8:aa::195";
  };
  table = 10779;

  # https://ixpm.kent.exchange/public-content/network-access
  peer = upstream: family: address: as: {
    from = upstream;
    source-address = local.${family};
    neighbor = { inherit address as; };
  };
in
{
  # facter turns dhcp on for every reported nic
  networking.interfaces.${interface}.useDHCP = false;

  systemd.network.networks."40-${interface}" = {
    address = [ "${local.ipv4}/24" "${local.ipv6}/64" ];
    networkConfig.IPv6AcceptRA = false;
  };

  # peering lan should only see port's own addr
  boot.kernel.sysctl = {
    "net.ipv4.conf.${interface}.arp_ignore" = 1;
    "net.ipv4.conf.${interface}.arp_announce" = 2;
  };

  # no direct session of ranet3 over the peering lan
  networking.ranet3.settings.link.direct.exclude = [ interface ];

  services.bird.settings.protocol.bgp = {
    kentix14 = peer "upstream4" "ipv4" "185.0.24.1" 40115;
    kentix16 = peer "upstream6" "ipv6" "2001:7f8:aa::1" 40115;
    kentix24 = peer "upstream4" "ipv4" "185.0.24.2" 218849;
    kentix26 = peer "upstream6" "ipv6" "2001:7f8:aa::2" 218849;

    moedove4 = peer "upstream4" "ipv4" transit.ipv4 44324;
    moedove6 = peer "upstream6" "ipv6" transit.ipv6 44324;
  };

  # uplink drops our sources
  # announced space leaves by transit
  services.bird.settings = {
    ipv4.table.exit4 = { };
    ipv6.table.exit6 = { };

    protocol.static = {
      gateway4 = {
        ipv4.table = "exit4";
        route = [{ prefix = "0.0.0.0/0"; via = lib.router.bird.ip transit.ipv4; }];
      };
      gateway6 = {
        ipv6.table = "exit6";
        route = [{ prefix = "::/0"; via = lib.router.bird.ip transit.ipv6; }];
      };
    };

    protocol.kernel = {
      kernel4 = {
        kernel-table = table;
        persist = true;
        ipv4 = { table = "exit4"; import = "none"; export = "all"; };
      };
      kernel6 = {
        kernel-table = table;
        persist = true;
        ipv6 = { table = "exit6"; import = "none"; export = "all"; };
      };
    };
  };

  systemd.network.networks."40-${lib.blueprint.hosts.bluebell.ipam.interface}".routingPolicyRules = lib.concatMap
    (protocol: lib.map (route: { From = route.prefix; Table = table; Priority = 10000; }) protocol.route)
    [ static.static4 static.static6 ];
}
