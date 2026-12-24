{ newHost, lib, ... }:

newHost (lib.fix (self: {
  name = "Kebnekaise";
  hostName = "kebnekaise";
  platform = "x86_64-linux";
  os = "nixos";
  provider = "vultr";
  providerName = "Vultr";
  type = "server";
  tags = [ "router" "kanidm" "glance" "stump" "backup" "ranet3" "prometheus" "loki" "csp" "ci" ];
  age = [
    "age1rd7x9w6f0fet9c3qn4030rgalm77rtjgfa9hjame7wshzq3quspqgtfkpw"
    "age1pq1wyjv5z6xjwq3xl99efg0kc3qnw6g9603w4gq4x6t6ywzd5ft0z267qdtduynhgm0kp3m8097xzqy6a6t4zwcp0lfvkyytfptr7ncz8999u54ytlzyyht03egmvq97qzqsg5czw6x23v5ucdgrtemrsdzgwd0q6wdzve968zx767yg87rvz9pg8vpk7geadc3z3vsx6kjhk8svtue72r2zhq64annnp9j2xz6vzpahs9rtfya38jq7wl82s8n3xv5pdtx3ww2ldg34kmzktkhdrl35asuse2q2z9gszrrxsd0kmav73dq6cnvgnqt7ulv97hrjp587d05pj35aramavensxhs2hlxkp44gv5xygexu6wtq73tfz4ylwfs6ydz3q9mzd7vqztez3d3ka4pak26jzzfgt3ttxqse33drddgkhq503jczsygseewzv3nryau8jmsg5zqdxqh8e7g3scmjpwhydrzwlzqw3kfw9hq5cawsyhuj4gs5f3ealnnkv9fk2x99gr98crune6srv843dw343h2ujzujvpg8sgxhk2vczxu9055c4e9qypt8rjsu90zvawe0qy40pygee2rx39rzzlufe6x40dkqzcpz4nz2qnypyqvv4ngv0hfwvypt695tke8dvyy3m37gw79k7p0x6tp8ldu6rz9dszcccylwx0huc6p7w6gjksc4wcmrwfrjg4awpc8cvrx4zp98sm8xrerypxmt2y0zea5n7dnjlhyq4lfu0xwtazv34tz4gs635lwqqx0dwhcku43crcqy0ajclyhdyptjtrqh4x9ke2v93rq9shc4td3s37rx3vng74c57kug77sxmzxxy45y26tytryp5j4dn8pcuzyp353hkpgma22n6tpc2pm0gqssj2t6fqn7vu3kwm4vt36wuqm2nxw83yjruppu0rnkxyerfr5scfzx5vm5y4jfdlxh5mvvaul5zzc0sfcg7624gz5xplt833se08m8xpnzxzcyghhwj5qwcsh8s05l6gqwrvhxt35qkafvdv9k52lz9m9k82ec948dxf9xfc8kmr64cwqsrd5lg5vdfhkg62nxs4glur2mwpt447yrwhcxf9q2s62pdumw4euesleqjx4s9jnqpuycarvjlfy8hhef0nqq5nn9ggctxm9lg2mcra4v8ylhg0eqz3g4v3tzkmqjz5ykth4e2hyrt9dfgtypcrgpg6v3kc2pxkxkxekjw4erpcnhszef3yase8ytjr06pgyyxqnype2978njpjv55gf6hrxnj5rw33zc6uw5p0v7ksxlcc4ksvt7w2mdsjy98uvvvcpt5mlzfr5nx2ryuyjj8rf2s7zts6g586vnsszt9s2nsaw74tfqp98gxzyfcnhe0py4ns2gvpw4vur82yz2lrnvzpwkujy6a2r7q5t999cf0he0njqzqjkf0r98q6u82p5zp5p2lplykvgp92ylzxw6sfys4hzytts2fzz2ajjt536905fr3n6ht3m32nzsveyqd46e85nf7ct2y0pew69wpa2sv9aakpc0wesgz46h3hcndnt4ry2hcn22ugqqq3ksdk0yxhrpgclnl7fnavxk4n8gkl8eygd25aaz37rnykhchk4kaflpqg8t378j8tc8dlhgmsenwm2cjzvegdepettjst9z40fxgyfhjsh2ty778jumcc85lefeqsewzazunyxnra2sl8cf2frenqakqqmrmxzcj24k0tkrez55v83sq6praw8377tu7vpfplh5enc7jwwn3s6zksx9le92zu0e3a00w4dd5z2jyae9aphvef4q4ydez47rwv55ly2jrfkmf26dl2lzd06g56ra9xp2ass2ve2y6z0s9fs2rxrjglvzcalkt70e0r2c4gjkmcaz53k2qme9nlzrdsxm9qndjvptuny7s7q"
  ];
  meta = { city = "Stockholm"; region = "SE-AB"; country = "SE"; continent = "Europe"; postal = "111 20"; };
  interface = "enp1s0";
  ipv4 = "70.34.200.17";
  ipv6 = "2a05:f480:2000:1d20:5400:7ff:fe0d:ac00";
  ipam = {
    interface = "dummy0";
    ipv4 = "23.161.104.150";
    ipv6 = "2602:f590::23:161:104:150";
  };
  ranet.endpoints = let fqdn = "${self.hostName}.${lib.blueprint.provider.domain}"; in [
    { serial_number = "0"; address_family = "ip6"; address = fqdn; port = 13000; }
    { serial_number = "1"; address_family = "ip4"; address = fqdn; port = 13000; }
  ];
  ranet.gravity.prefix = "2a0c:b641:69c:a210::/60";
}))
