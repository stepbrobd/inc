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
  age = [
    "age14a9flsktcu5w6sxgqak04h7l4t68hxe4dafawk2w8x89u4g4pf3sra002e"
    "age1pq1pemqxevpz4d6jvta8j8j9y32y32yl6gtqvxvchkq8qek2qp78tn2zchmslfdsh7e0yhlc97rzezjee7v4j0d4fyr03wznnqyycx2swp9j00uxwrqsx4cjvysr22jl0zsjq2g8wldvk3h2wy02dg8a3z496l8jyjc6auekjadxjg6sqjetsj8wz40y3wsxkscvqjrfzjyjq4kc7v8epq2rrz5etyjgd7y5m26dn388ytsfmp2hs95vv98qlncyqrnynrc5gyxauq44jt39cs8n0pdckxw0eg9mhrz5zupscvskgszv7qlx3sl06rrx33kee2v0ncxsrzyu9p5c5mfm2vnwn6lsqg6xnzmypj64lgqcmwqevpav56zm275j5n00nyus3xcfwwrdfhaqyvzl0qkt0qx69lf3u6nw32w2xryz45fd4y2lfxmzqqy0xulw89knvvyse2255s2kqr5sk2w5dj325jp3tp8m6u35suwnpy9fsfanzstv524ddlfd3naxk467yr397cha4epppagc8yptqvm2096us4f8cv6yurmr5a5j2eax9uvny799jrpmgfjwdhqgyp5w77u794g88f932mxdg62pd8yuym2mwtxyhu4al03pn8jdwz33xqz0pacnc4xn2ljg9wld9qjsqp97xjmxhej05qkf8sx2wpcvwnz3xelqlpfve3mqunmc44r6x3tazyr8qvfxft6engle80hxcasxcrr9pf6e3qmt566c52jeqa0u5u5dcm25q4h0ntn3vct8v5ktvfp4qf88wv9vcp22nvn8wh2nnyg7q2gfjpkj8rngmrc8zt9aadzq97ta0nyc8ay2kwgskewnamw0wykfdpckcezyedd5vueczgexvqj84cudf68wgyzvyc3svphs744gaygznafhtzf80x7zvs57kkxvs3tzp46hrrg2xnyxdq6jhfr5j5tektvqmttzkugsfstyxx9lcjqr6cftgk6kv8zc5kq27dh3jz2vnnmtzdyvseta9gaslzqy5f2g7hugg2x2uk8z72mdapgyv2pkes4ctluhvagp7evryj8ruduwppvef44pqyfwvch5vsc9j2kcdpgk76n73d98en79syr53zy3z2mfxuavlxc2mqum5dunxev0w58sa24ug00tcvq7tjy48dg5yx2jlwpngdfvgxzcyvf97recwn3ere60dvm9xm7nl422egxzkj7nguna082jcnk32gc7p5z2hc72f9twl93aenm4eu2umd2v2d5kd20vwmgk4pn35xyn0lqt7tfvretaswrn6wqc9atj4grhl2ksdezexsjzwm46kd6ehvy96raw7pjpjejwf5r9lak036hdgf5k5mmnydm6yvp46z64cs8q0zjgukjcmzmjpxdsq6hm5xuv0ta28yvwmy2eguugy7tpyahtq7q2pvj208dla226c9hxa6tc8jl5dysczqe9cvmcfqrrx46tcyvvc9yz9d0rtr4c4gylckrce9vk5vysd4nalyskdkpw0lm92k44rxzxchm87sm3fdxnlvhrjp4r3j675y2udzvlvd8gewys5ncft86md406qczf2erg33qszaenjxayvyzj5yra0wzw7wprjm58yeuq7xg39e3666xe86ehvhxcuwww329l2zsgfrul38347lw4ne7d0pwsskw6z6eu8p5w9yl29nl3zh9zf34qqy6gvt35xyht8le8psmyvcj55ustegzn3m9ysaq9yr4lznj6u2tcf3ph2ntq7hkhx5nlpchltgsv5dv0q7qxn2ckp7f63p5fpu8gefu3sz3vw38cuxcz0arfpgt23anwggl28xpvm8j2wm9atp07ya48z070pz2902swvfdamfzgwsl8pkca389g2gm8mduhntd39zmuze8445jd2v6gde60gzmtmk9"
  ];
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
