{ newHost, lib, ... }:

newHost (lib.fix (self: {
  name = "Rangitoto";
  hostName = "rangitoto";
  platform = "x86_64-linux";
  os = "nixos";
  provider = "moedove";
  providerName = "MoeDove";
  type = "server";
  tags = [ "router" "ranet3" "prometheus" "loki" "csp" "ci" ];
  age = [ "age1k4srr4uvgvxhjwq325j2pl4nnfu2en2cay47xka0xap5nw06y4pqwc0hhf" ];
  meta = { city = "Auckland"; region = "NZ-AUK"; country = "NZ"; continent = "Oceania"; postal = "1010"; };
  interface = "ens3";
  ipv4 = "23.152.44.55";
  ipv6 = "2a0f:1cc0:7000:3600::a";
  ipam = {
    interface = "dummy0";
    ipv4 = "23.161.104.137";
    ipv6 = "2602:f590::23:161:104:137";
  };
  ranet.endpoints = let fqdn = "${self.hostName}.${lib.blueprint.provider.domain}"; in [
    { serial_number = "0"; address_family = "ip6"; address = fqdn; port = 13000; }
    { serial_number = "1"; address_family = "ip4"; address = fqdn; port = 13000; }
  ];
  ranet.gravity.prefix = "2a0c:b641:69c:ae50::/60";
}))
