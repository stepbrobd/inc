{ newHost, lib, ... }:

newHost (lib.fix (self: {
  name = "Faber";
  hostName = "faber";
  platform = "x86_64-linux";
  os = "nixos";
  provider = "vultr";
  providerName = "Vultr";
  type = "server";
  tags = [ "router" "ranet3" "prometheus" "loki" "csp" "ci" ];
  age = [
    "age10r8mqwa6g8wz86ggk5thkekcsdga8vmuh6at02m76fdrudja3ddsqgmlvl"
    "age1pq14x7ge6885aglpj5mff2qfly839zk28gskmqcpv6hctp4gkgv6j22mrzg5qfpezsy7vuxpsuwu4de466jdn7dzz27dy8euj20erchmnjpeljhjcprnd2yc6fxgvac352xnr37spdfhyen8v497qrzlv4h0x28ky0yrzy3pug56epg22jrqg0rx0rpwd525qkgtc2ftkt64l9d083ek4z6r5sx73qppnxkemylh9fehvmed4cmdm79rqks3xdwe82vufkjyu33xgr6a32q4k5ket0m6ack0v3gv39yktpze08d0d5p2zetgpgccy9y5c6myk5p28gghpt9jyvg9qqhsdmpeps30rjvcyekhcdn0cyn6mw3zcd9rwjf6y9ay9n3adg8jjgc8jcqx220v7wdmk5sg9eqq2hrwjllsdvrjqtlt9slm8q47a03dk8jd33np8xw243ktzsq3es4juvx8t9sndh6ymzz5hft5u7qg76ps9sgyjzp6jtc5uqvt4y8elhevtjcewsluxppn5ntaa3r9kwhqqgnvpy4yzyhq5vvgcnqsf9lh2qkwqzu0hy9klngf3992rkhhdh2n3rhz8ysx6cj5g6m04rr0x63lpz4qcvdcuc2gywqvlrm4dh0z7hdfz7w42xqj5eq8ef8fxnf57qpk9u20qce63kpjrv3hxl62dgldg78qc6yq86rhn7hq9tnc76payfnhsvsv9q5prsdyacj5eeaj6kg58v4eumcgnmf3wwp6yvx56ekhvpyzw5594lfexru58x9ruem0ey2r79mvt84st7w74hqcgvmnzetgs7y5ws2zry05jc374typxnzyemxp5tz5q8frv4v7u9xpv99a2fp9sm7qsmu7syuvp6uu0yhcwkpk3zr2q7hh9ha62fcynyn25tkxgf399lanftd3fc8fwn8nwzvcasd89nlt2jjfz7tsxdg7qfc9hfjykj8gzcnwgg3rracvan55lxc25hqycyzuyezgec8gds4jq859txkg4r53gpcvravzgyqh4vezh6r57s33ecv7s5h3974st3a8rsdkgkvud4y3vyyl76fvpdqrdvuzqlal9m5ax3v0mary9zexlvzlxl48atk7cgn4p2kj87rvwnfng4hrxrn4du3fuhmk85sgjnkca25jcfdg4tfc648drzuvs0rryxtkhp002jpl5fqj85lgvztep00nsukwy72xjafkyzpdznvx77377srhnqm8qe5494zzv2pksnkxg4dgzse570yp3y0gp9qkwwa3xajp5cfmtggrqztz5yey7w3v3qcwwz4p3hq9y8t399hkywapepmjx5f3wqpefv498vcrwdrd6f29v9yrmzfg0nd9wcmjetedkz8xu9e3sd49mde0r77kw0u5g5ptaakcll2q2ecscr96gw9689le3dpdqpvzdvak6v7qwwj93uctrsty0qut6lrgttmxaap0wpyjdtfx6vywer8kutdcz2jwpqqpz3ru6l4yh8n2ypp4wjnnxpv6jfvw8rneht2qaxuu3dx9jushfp9wulyjrkxv7x0ewyguuj4lv5chmp89d5eyw8h8wavyzft07scksatpkayweg5cak53gqeluc3g558we93vqje69c2xqmue5ycxe02hvke5cdfw67e7aavl7dh98rhpy0vw38rk5y74z3e5pqyz75zghvq20l67j6q43m6hmpc0pkxcpsje08th9pt8ysnntv6aakcql45pdkztjht8ayewkpq9rth8a48gyaryz0rhv4927vj5k2xzw8ly4vy9smvxlzy56mvd4xxg84qhyj8l2290m65fkap92tew0wphdartt0wqh7exv0gsnsea5r47nj5jx6e5x9qy9zajn9a0wjp57heu5w9l6vwwumjqe63kcgh4petnwefnkwlvyrhn2ew"
  ];
  meta = { city = "Singapore"; region = "SG"; country = "SG"; continent = "Asia"; postal = "139963"; };
  interface = "enp1s0";
  ipv4 = "45.76.156.95";
  ipv6 = "2001:19f0:4400:7881:5400:7ff:fe0d:ac7d";
  ipam = {
    interface = "dummy0";
    ipv4 = "23.161.104.146";
    ipv6 = "2602:f590::23:161:104:146";
  };
  ranet.endpoints = let fqdn = "${self.hostName}.${lib.blueprint.provider.domain}"; in [
    { serial_number = "0"; address_family = "ip6"; address = fqdn; port = 13000; }
    { serial_number = "1"; address_family = "ip4"; address = fqdn; port = 13000; }
  ];
  ranet.gravity.prefix = "2a0c:b641:69c:12e0::/60";
}))
