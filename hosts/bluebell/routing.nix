let
  # kent ix port
  # NOTE: dont run dhcp or send RA
  interface = "ens4";

  # https://ixpm.kent.exchange/customer/details
  local = {
    ipv4 = "185.0.24.141";
    ipv6 = "2001:7f8:aa::141";
  };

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

  services.bird.settings.protocol.bgp = {
    kentix14 = peer "upstream4" "ipv4" "185.0.24.1" 40115;
    kentix16 = peer "upstream6" "ipv6" "2001:7f8:aa::1" 40115;
    kentix24 = peer "upstream4" "ipv4" "185.0.24.2" 218849;
    kentix26 = peer "upstream6" "ipv6" "2001:7f8:aa::2" 218849;

    # moedove turns transit on by request after verifying route server sessions
    moedove4 = peer "upstream4" "ipv4" "185.0.24.195" 44324 // { disabled = true; };
    moedove6 = peer "upstream6" "ipv6" "2001:7f8:aa::195" 44324 // { disabled = true; };
  };
}
