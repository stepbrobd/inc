{ newHost, lib, ... }:

newHost (lib.fix (self: {
  name = "Highline";
  hostName = "highline";
  platform = "x86_64-linux";
  os = "nixos";
  provider = "neptune";
  providerName = "Neptune Networks";
  type = "server";
  tags = [ "router" "ranet3" "prometheus" "loki" "csp" "ci" ];
  age = [ "age1qvcaxsqwqf4cs83pc646w22g4kq44xuvj2jvy2g3a67pjem2cazqn7x0tl" ];
  meta = { city = "New York City"; region = "US-NY"; country = "US"; continent = "North America"; postal = "10001"; };
  interface = "ens3";
  ipv4 = "172.82.22.183";
  ipv6 = "2602:fe2e:4:b2:fd:87ff:fe11:53cb";
  ipam = {
    interface = "dummy0";
    ipv4 = "23.161.104.129";
    ipv6 = "2602:f590::23:161:104:129";
  };
  ranet.endpoints = let fqdn = "${self.hostName}.${lib.blueprint.provider.domain}"; in [
    { serial_number = "0"; address_family = "ip6"; address = fqdn; port = 13000; }
    { serial_number = "1"; address_family = "ip4"; address = fqdn; port = 13000; }
  ];
  ranet.gravity.prefix = "2a0c:b641:69c:48d0::/60";
}))
