{ newHost, lib, ... }:

newHost (lib.fix (self: {
  name = "Baldy";
  hostName = "baldy";
  platform = "x86_64-linux";
  os = "nixos";
  provider = "netactuate";
  providerName = "NetActuate";
  type = "server";
  tags = [ "router" "niks3" "backup" "ranet3" "prometheus" "loki" "csp" "ci" ];
  age = [
    "age1z9lj8dhfs84z9gngjgydn5zmyftnn58ns2llxckd2kpd6j7nd4nq0pgya5"
    "age1pq10p3ch7kth9yscmwzk2d9yygaa43zx8hvwr6jttwj23v47w2tnng4ty8k8wfpwfw4d8pfmpekg2fvqvlryn972e0cl227fyzj952zfac8nngkq3yhm2nwhvngpn6c3gv406fvg35wx3nc05m7vkxtfvp2vt3q26yhewgx7pfys5zvwd05860nv9897yj87j59syftrkqerjcuzx4m7a6am3tfs82yjpv9nsay8g6f594xpustlxu8wr4khyzk2000zd4t6q6wr759yzuzxrz4qrw069xwvdrchn2j2xf3ctzvqsc3uqh4nw32jsqzfedfggjmyrfzw3am3stj2s9znpa8dt6s99w20gda9vucud5ufev8kd0qjqhptwe0hvt60fnfr45keczyk9z7wytvq9fdg4q202kzrx05zmuey2qea3uyjckxjg3xjrjwwhzj25066fxrkprzshpjd6pqjk5f4zr8pfqdmaenzc9f20gcy73hsryrnse42skx2q5jttq2vwtfdd3yvu2ufj6c97y80e442dez55tyj3fjw5u5va58jut6598stp9d5xt7m099r42xe8g6pg89qg666uv6mw4vfmeu4wuqsguv77pudvmsqlqrz7y3kpsxg7ddljm2fkj96y72r39mjpk23dczvyfu3pdwckpv2lev38waj5gwu2390eekst6me0nt8k8letvvl3pphesvh73srmpydud33qg4eym525pt9pjhlv5n3lezgw449d5386tsxa9x03ajhd7d9x87gw2xlk5t2hyg2gxcg9s4p0mwws3q4y6rlesytczxetk82mmynzx0nvtpr7zz0vsmy2vpzf6wsx0ax9t3ccnrdlvp3aw0ntthje3xa22yaav55qav9vd2vn8yqdssupml82qew8fhvzn4kqq7x8zr2j9kgl9kq55cqg0psqcfcfhk5767epsuvpv3hphnze6m6k0u0japfenmyv648rnwkv2g5mzahkmvr6fqvsry3mjsp0p76tqhjz25zs5paka6euvz9dwycxzygaay45kxy0cu54mj5cnu6z6pnvwz8w7f9slf0lcu0spfqvkkpxahhw32c28nd7xrwdrxu2flqjja0xq6qps6nrcs48yay68ujaa2clnfgyjeve7e5jkp5u7sq22aapp5xmpztn4qy7ya4g0gygd04j5yh5cy8t472tv3krxrz6c2zdatjfmz9x6trzxljegjjkr5qttk7s7gyznqgvkrr3kxavk2wlvng6qzwk5nkkgnfskmtvkvq8dmmcr44kcxnwj2ms7v4j7qvsrky2hz4z0dj0f53tpd92ewncekszzsvvrltsl3z963tfwxgvpmwhkys6qsz0fygcxq3z2dl7trlygp3562zqyc0gw7jukx6wn47jkn45c288mpct99jn9uy9drlyakdcjewsg2enxem446p7es2k68hkzyqjn4k6qw79j9llz6kjepwrszhnp5x72vp3etcz3grkyfjwg2tzmuy7n4wyrrg0efrjxt9h3pv0uhzvul3xuyycupt4ehcjqqyqscaq00u44e50enakzn8qumya3xu32jgh9wqpz9dx8t4x5l5zpt5ywu97ehrndpe6xryz7z38sj9xjfmc50centn2dcy3sapg9lxpr54zk9ccu4vu7cpamecw0xq7djcssh4kahfwpenty9v25vjgephsfhgr2tehxz4esg3pf7v9nlxeyyx5e8fv8r9fdfv76kl97aleuqelahp4h4f5nzgf5qnxteegnsgjjhkqu4ke9h4p9cq7agqfeessz66hh48kerfpsv78yx8vw0uh8zxqlaan39cvcmclmq6muwlma04syacmnuvlp64wcwx7fmzyjdw46psu9rghgfveualmj0jmjy5phwuck9w8krkruwl2yjg5dpjzaf"
  ];
  meta = { city = "Los Angeles"; region = "US-CA"; country = "US"; continent = "North America"; postal = "90009"; };
  interface = "ens3";
  ipv4 = "208.111.40.54";
  ipv6 = "2607:f740:c::a49";
  ipam = {
    interface = "dummy0";
    ipv4 = "23.161.104.139";
    ipv6 = "2602:f590::23:161:104:139";
  };
  ranet.endpoints = let fqdn = "${self.hostName}.${lib.blueprint.provider.domain}"; in [
    { serial_number = "0"; address_family = "ip6"; address = fqdn; port = 13000; }
    { serial_number = "1"; address_family = "ip4"; address = fqdn; port = 13000; }
  ];
  ranet.gravity.prefix = "2a0c:b641:69c:6c40::/60";
}))
