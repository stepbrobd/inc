{ newHost, lib, ... }:

newHost (lib.fix (self: {
  name = "Bluebell";
  hostName = "bluebell";
  platform = "x86_64-linux";
  os = "nixos";
  provider = "moedove";
  providerName = "MoeDove";
  type = "server";
  tags = [ "router" "ranet3" "prometheus" "loki" "csp" "ci" ];
  age = [ "age14a9flsktcu5w6sxgqak04h7l4t68hxe4dafawk2w8x89u4g4pf3sra002e" ];
  meta = { city = "Maidstone"; region = "GB-KEN"; country = "GB"; continent = "Europe"; postal = "ME14 5NZ"; };
  interface = "ens3";
  ipv4 = "82.38.117.181";
  ipv6 = "2a13:a5c3:4240:7000::a";
  ipam = {
    interface = "dummy0";
    ipv4 = "23.161.104.136";
    ipv6 = "2602:f590::23:161:104:136";
  };
  ranet.endpoints = let fqdn = "${self.hostName}.${lib.blueprint.provider.domain}"; in [
    { serial_number = "0"; address_family = "ip6"; address = fqdn; port = 13000; }
    { serial_number = "1"; address_family = "ip4"; address = fqdn; port = 13000; }
  ];
  ranet.gravity.prefix = "2a0c:b641:69c:7fb0::/60";
}))
