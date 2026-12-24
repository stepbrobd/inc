{ newHost, lib, ... }:

newHost (lib.fix (self: {
  name = "Toompea";
  hostName = "toompea";
  platform = "x86_64-linux";
  os = "nixos";
  provider = "xtom";
  providerName = "xTom";
  type = "server";
  tags = [ "router" "ranet3" "prometheus" "loki" "csp" "ci" ];
  age = [
    "age1ma866cuslrcgvtdjnnezy58smq66p2zsdduetm0deud2c4xxygts9vvm0k"
    "age1pq1vkmvmgxmgf3gg5qn8wufr62wudargwtr4tfhka25tp2ezyn6q7ygye2mh8ggk2uhsx2m9syc3m29cwlxhsvmex7yk6wchat4a8ty6j9rydmyssxj09tva4w28s9mt2r40560gh8vhpueruc46mq5z9e3fxgry93xj5r38pd9vk4y26fs8z3wvsszkdzaaserfrzecvwv4ujyc9rn7d6p4gjyl2tngcdp9zzw9fncy8yd0keufwuhmhsvc7pdcmy2gujz49aqfecm9r94yyhs3dumkrrwpqauyvrtkhd5s0xhpvss8pcch9as63zcvlhm5r8ntrpfmpk2dk5cu4y5sdf8sd9kegtw9yqaq7c243s44gut8kcsk4724ffnpxd9zu3j54pewjj9etfcw7jdtdyprcc5te5tvcsfgcca7q8ndr9l5aaq77hr40rmg2xx7rrnua4qus5fevusjlzfdxpvgrprk9s03fdj56wktr96ppnj5vzye5mza05vmrc4ztx0jqc42qzwxdn5v7u34acertr33nnthxwf9jpxpqdgww4frrr02rcu8yz25utw7ntgsmux9xsrndy3ksqp7m97vgz2l862nagtvu99z9c3ld3ktvpqnr462mffvg3wsux3unqzd5nc6hp2dk2twvujs4f9kqp4j42q9zzuh424v0gayarm7kgww67f3l0kwpj5sme0cs50g7y7sv3xp4wfyqqud9u2sk3sskchyuv63zcx3xlxfw9nyeu78ey7yjwreqg9yz5e5nwszsjsapkdpdmsw7xpd6r72eyrxeyxqy795atmjgdv9kce8rhjege76sg7zzzfq3exggr79fta5wddkx3zqa7vd8ph0k8x5xtatpgamfc708nqv5krqpyvfnj6e92uz3d93ds2jy06rd7ac575hjl8ujupjas4h2fchchsxnz44s2e6s6qp662zump08ryward6qvkpgj5pgyufqpuc9rgyukngdc2d2j9p7qrrvt95tjm0rzu4pm79q9zudppxuyzpar7qfhgy5h92x3y58dnkz96v84508np9xs5jfzvz3utkav2f8jnppp9jqkv45ucyy5y5n42kx3h38skepz8rcmypc2c8wqntcaxv4h3dscdrnz9u0s9zafr0p2jwx2s7ftuem9gyp9kwez9kl5vqgfngepszezxywdpgfsmh69500lpax8z7tqvfcnc9g34tmwqr8my43vkxq7r8yapymqtpr4gz0qcnzkqx5k8cufhskkx0denqer77xucm0xpg8f525c5x2gsf8w5mxdj39r78d5n26akjpcrs45pfxfvz3j3r9q408vys5e8pgxyx20x32nz9v5gz34gghczf9585xaykk4f7ngstqrp867hq33l7jsw83zahsgf809n5pa63f8sw08zt3dw5fnry6e9kjvsvps79qy46rrpvhfrl0wpg0j72jtz8w5vyfftqdc2fyltvqp7y20kmzmppjgu46vgppcjytu3esz8qcp5pp680zzrnkwtqrm9553vz4u2djgee8ayxa4xrj8wqk87u4ymt6ceycsux2c3xsd8g7dg2qg4re45jq2x3yrvnsefk2qagesvy3vr5q2c58dyz5zt0t3c23389fuefne2qd7sc9k45qnlxv5wg7ft2xtv2yd4sasnwj8r74gp8dy3lhf8xtsske03zt6e6ddj7a9j46q9zstt0mta3na38p2jnzrnjczxyg5c0wx7hjpkcw2m6wclmcy5ezmzdju8wh6ed3k0n9r9njcsna38k5w6cv0qajnvst9wg72xua7ukd0kvk2v6g7m3dzwcpmmgpv3aqh929wpqsetxgl9ygcss602zzqfa3f2lz0v99y40njjur337s7dxuqujkfkptsemzr3u3grytrx7cp646dxzlyfycm904d2"
  ];
  meta = { city = "Tallinn"; region = "EE-37"; country = "EE"; continent = "Europe"; postal = "10111"; };
  interface = "ens18";
  ipv4 = "185.194.53.29";
  ipv6 = "2a04:6f00:4::a5";
  ipam = {
    interface = "dummy0";
    ipv4 = "23.161.104.128";
    ipv6 = "2602:f590::23:161:104:128";
  };
  ranet.endpoints = let fqdn = "${self.hostName}.${lib.blueprint.provider.domain}"; in [
    { serial_number = "0"; address_family = "ip6"; address = fqdn; port = 13000; }
    { serial_number = "1"; address_family = "ip4"; address = fqdn; port = 13000; }
  ];
  ranet.gravity.prefix = "2a0c:b641:69c:98d0::/60";
}))
