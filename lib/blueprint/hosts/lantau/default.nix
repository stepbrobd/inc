{ newHost, lib, ... }:

newHost (lib.fix (self: {
  name = "Lantau";
  hostName = "lantau";
  platform = "x86_64-linux";
  os = "nixos";
  provider = "netactuate";
  providerName = "NetActuate";
  type = "server";
  tags = [ "router" "ranet3" "prometheus" "loki" "csp" "ci" ];
  age = [
    "age1rlm9fps8u5yhpwg0xwa7cp5lengkuz0ws5n7j5szqcr4lhnzzflsazze4g"
    "age1pq18ayfale9taag9duppjeyg353xve36k9ygqeygcqgewqsesq9j5tg8amhsrdcnn7tg5dhmjnjz0dmx53yex0mwyfphn9tn93uq77t42ge53954sfcuxqns63lqwsndsv6yep3w4ds55tvm96aas4zwlzmz83tjavvky5wlegce935wtk8ytg8frd3zq6d7f5xsszqk5xfpffa83padfhgrp3fjrd6cwxvt5ulvshy7shv6c3vvj4px7wtdhfxjjm5f3ftm4aeu299j9f5xv5mnptpq48pk6ew5gfnpz4zkxg0e20afy3s4sdxpsp5f0lj2tfc5ue3k2smrj695ffqyasssxmxzdvnz08pjedf6l7zr4y28xyn9x204vyfsw9vtrfuk9myyffq2crep3g7tzprssq9qwhczck8n046s32xr5cxw32h799xf02knpcrcwg7hkaxvca4aehsslslvylq6gwc97j34rxyawn2rn7580q96j5x65yqwdsrf3atjac2ctdashxzm3630lkrgl0kykvvfqqdc45z4d9zct45h9q8kqrertun4s3yakzgarfg9fargeys5q073xshvjc6hr5633w6kmpdzqzhrf65d7477l52ns2ejk755nc20x2gmxtkr6p6ervur4cffrrtzc72893kd8jj7uw3hdt49w7gmdn876xv0cjfwtdzfc7vpq94fyahj9mqred5ep62c87epfkwcglxvptcywazp65jsulfgwz6ep8x8vcdsn33mfsc9tey4qzg8t86fjq5wxgta30qdfgustclpjyzavqpsq3kmgynd9tqyx0nuak4vp4y2pmsl4t4ngumgs4tkcx2lermjuf8mwpjtmr4fv4awy00zudxnu2yqvwzx0qxjprux8pm4zvlrtvfl2yecfrrpy8jcp23n46td8aq77vk0cvlwwee8nqdjdtj0js2sfpmpcp3vht4rdgh9uxwpjnsxucrdnxdq5s9gysrh0925dpj7jze3dupqlcymsg0zkvwygnsfpnzsu8sveg7yydfsuu3z5kr48tpdcn3j8lmg5j3gzrmlxw8k6npqgadzvx843yaz9xttmkt6xw63l5ztjxz9r9kp2eynack0f4rxrznhpddrz6d8gamh9448l7m9up3vc7rzkthp4qck9zr8gtyfy20gp535fdtsy3uplypw97y0wafq03pw97szcrt4qcntxss4svwezlkpz94qfspssef82m487umpxp62xrhcrylm8qmmzeps0sgr2wk2kyphuvzzjcc6uktxu079w2dtq5hnczvs2jcddutrnhtw0kahgw3z27qz2a8cuwkn850jpaagk554s4z59apvyvchepyg2pdwexp9a72tgdpzw6v2ex5x5pxy47g4ytdlta2z2susncz2lccpqan5993tp6c7yqpc0wtx26v63stjaqggrxyp0fmk6rgpjw4c7czh3tmudxxdxcj0d0xw3q9tzg0szmxv95tm5nnwmwqhsstew35nwwgdnec6dzyq33f2ss0yjy7jj5kwck94eepz76a30h93pqtlu9ts0nkxltgx7ay5lu3kax68ege756p5cxhtl2jwn7y2zdfvwn86sr44e26vntcnf6plgv3lx2f3fvhf85m34tjjq0qkhy39er2jgdfd7s3h0vss7grjwumzzwdatvtylnx4enx0004ug6ymxtltr7p4xtc3lja244kqgf4cr9us0xz8fvtxe5fnw9jnvm5tgq4yaz2aql6zxdujdam6tplk57wvcypgvunj7l24tu5vgf5wuxynp5n8en60a2nx9eq8p24p0qda0y2xqhrujqe7hcwpnv6d9yzuhhyz7zjeey6vzg6ua7gh0m04vqmxm74lhezgupzef9vjamp4ayusxfy5dfprqjzprfkk2pvyvsmyzww"
  ];
  meta = { city = "Hong Kong"; region = "HK"; country = "HK"; continent = "Asia"; postal = "999077"; };
  interface = "ens3";
  ipv4 = "103.6.84.26";
  ipv6 = "2403:2500:8000:1::71d";
  ipam = {
    interface = "dummy0";
    ipv4 = "23.161.104.141";
    ipv6 = "2602:f590::23:161:104:141";
  };
  ranet.endpoints = let fqdn = "${self.hostName}.${lib.blueprint.provider.domain}"; in [
    { serial_number = "0"; address_family = "ip6"; address = fqdn; port = 13000; }
    { serial_number = "1"; address_family = "ip4"; address = fqdn; port = 13000; }
  ];
  ranet.gravity.prefix = "2a0c:b641:69c:cfb0::/60";
}))
