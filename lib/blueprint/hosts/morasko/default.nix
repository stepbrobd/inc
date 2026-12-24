{ newHost, lib, ... }:

newHost (lib.fix (self: {
  name = "Morasko";
  hostName = "morasko";
  platform = "x86_64-linux";
  os = "nixos";
  provider = "pozman";
  providerName = "POZMAN";
  type = "server";
  tags = [ "routee" "ranet3" "prometheus" "loki" "ci" ];
  age = [
    "age1e8lt7zwnd4gf56ew4awdreh8yftyy4c3vmz9nv6l8dsdvue5vshq08ncja"
    "age1pq1w4zmlf8vtqzctwdysw560fc9hnr4mxyufa0azzr9k8zgxczf5qj5csup5me5fpjq245ytgw9gfy5ryzz5z5e57sl2yq0t2qqzmry89nkvyvgveaf9jc2ywtm37rv2pn3ptx2vh6xl9uc0990jdntgz5kkdthxeqxw5yaqesfz8fp3wv4j0g9vf7yvcxm72p4325kcw3cyuyujtqu2wap2ey2qgdru3q5fhv6kx6w2tpj8pqtuhtp7u2f3k7md07d63ds655l0s3stvpm300xjz78pyls9yflet63vgtnkm5dx9npqp79lh90a2dsz8qcrx3fqgv2fwvccpmtllfnz7nrrd28prxkwudwkcffsp4fz8ahe7htxkpxysswxcrnrn22plr6gewnpzhwr0r3cgpn3gej0qkuk2ll0x8g697a5anuknmr23nuetazkc2650xd4eztcsmktzlr9e5df8r0r9fsdvmwz2j995pu4q6lv6538q6j7yn04ssz6afnewm3ghhqgfnpjfpjk6z9svj5gqfd5rf0dfs6hejc4qkxnzw2sepf2jr3kd7cmwvg7fa403p8he6jw7p3qjt4vhqqxcyvfu6p5wtkd8ghmwl3h93jcwdf27q3nfvdksarww2tlzvx2mpyr926v040tnkepwxu24jsvnn2ghfkhpe6fdu0h3djrywgay6nuh0egnmwn0ndfnrcuw3jyqsqnst8djr9h08hjdtk7gapnzyhzd695z3tefl0u770vlyse45qeavqd5jpwy4zcdk3vuquq9fcmgsn3dy8rdr8jxevqa7tpdu8kls4x6rmtv9f6ywwnxnzfzqt3vnp0d2jghuqgtr55fftahgmql9j0r5aklzsk9dzht9cmkquwcjq4elmclg4hzmklvk9fu4ht4v3ff6jrpn32v5fguety9u8264ec4jw0y7y4ghsaknu2s39xyxn0w98ga8ldph6x7p66snmn0wznpdk2tvg8gdprxrcqgvka0hgwngsg28388z3l9955uskfcpvc2k4klj954r4kxslc6e33g8p2flsqer6ay75l79962atrmdhg8c630wvutqpv4t03cuhyl5szhapw3pheqd96hphmwy698cv0ystfyjkxfur499cd065g2g3qfqy2ayup29s8vwvc6m4zrhf2py9p9uey38m56y2v62njwlc5zzawssvhpwnc6uye8yf2w6khwk5ydns5x0ldkvqvmeh0gmgs9mlkwkqs40zlfrdcqvjpcz8pnkw568rucawxrxz57xqucz6tn6fv4s57k9snqa2xtmp3cje5j8uws8glgwrdurw2f6t4afuvfw59velxwkx20zjhwum3ccfzlnznwh9a995ddn73cpg7g7sv92ygrp9v4mh5e2g2tcmsv0snd2kpq996s943es4f0c4ls630knx8v5hufxq6uxvcp7q3dxrclew4vz95cnlzav86rtf5afnneczwtdp49rupvvfrpfh8gr3f5v5pvmj76prx2a7kqyge6vzfnn93g36cppdtmppvfjtwqp30h3x329fxeprkq5h506tm2050jeyz5fy793hdzavdyf5r2jrzgkt0t7myd3lufa8ltpftrp9j3ajwua85yfusk790ve59akj8g4tgagjepf5dr9l8juec4atrh3esn5fa3uvz9mlfqtjerqgcfdl92l9jw29wzn978tkt7pvhc4z26ntgknvd22q9juzfs3q5g58dfu9xxmhupeza5de769f24uy5xv26j7a29arzzerszqyhqah0nw3wksx95d6dqkfjykuffujwwej4z0823r8xutzdm6e8m5zmp8pdn89ygk8d427xghtwac5rlvfed5ukp8ctvnh0vmzl0ykgamt8p0j7hkxpdjk6rnz54cv0eveq7r030gq9qernyqz"
  ];
  meta = { city = "Poznan"; region = "PL-30"; country = "PL"; continent = "Europe"; postal = "61-101"; };
  interface = "ens4";
  ipv4 = "62.3.175.30";
  ipv6 = "2001:808:3:60d:f816:3eff:fe3a:8fd6";
  ipam = {
    interface = "dummy0";
    ipv4 = "23.161.104.134";
    ipv6 = "2602:f590::23:161:104:134";
  };
  ranet.endpoints = let fqdn = "${self.hostName}.${lib.blueprint.provider.domain}"; in [
    { serial_number = "0"; address_family = "ip6"; address = fqdn; port = 13000; }
    { serial_number = "1"; address_family = "ip4"; address = fqdn; port = 13000; }
  ];
  ranet.gravity.prefix = "2a0c:b641:69c:9390::/60";
}))
