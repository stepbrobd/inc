{ newHost, lib, ... }:

newHost (lib.fix (self: {
  name = "Timah";
  hostName = "timah";
  platform = "x86_64-linux";
  os = "nixos";
  provider = "misaka";
  providerName = "Misaka Network";
  type = "server";
  tags = [ "router" "ranet3" "prometheus" "loki" "csp" "ci" ];
  age = [
    "age1e466tkanyx0fa5pykvyqggsefnkefg5vp8jw3nmcxjljl5y4j45sm7zh2m"
    "age1pq1gl6s2nxec6sapsym2cggxkvg23c9utnhy0usvlxnws00sgqteuu66fj3gpxv5lgrw6mf6wdv48s52pk5frnljnpktfj5yayq62y2qkmg29n8rqpj9ysrt7r2g69t9rmckm6gcgvf9vv7x3xfw8smw7ek8m8jjkm8p8qvcsya80ez7g8ud9k8w6fyn383fw6fss3rwhyczjdnqcxtgws9q633hlspdum8844w00pqyqheep2snmq2l7ueqjnyvauzjxzwhvzzvnf2j2as2cs42etvsk0s7s7fkfy9fzff3jscqc5mnyvnsl9g0ktuxddzskdnn94y4djqpe4h9tppy32vhq3r2k7j9gc28qypuldjpxas0g4lyxnq22496adwphmra4qjrm2djz6huyqmkxjutujh4mqswc48qke2kcym6a9plt49wm7q5ds9sxm778xx2y6dhrqcq4cpe893k6s0yydu3zq2usvmzkwxd5uyjq9j3f5hm64x867tkd9ynw80fndupdvxy75m6vyqq5pxv9nqg5zqe8zey5qdghfe4uwgkgfvgkm5w98ak7juflevhn7kfajace02609u3ctr6zm9re7ykh52q725espw4ueqsmssmeg45m4nkm0cs3r6tyt6lsam7h9crl9dv4hghxyv9pv00sr6wcwfwt9dsarsawk9jkn6kwae09sj4x4fc4v75an9xadr4knfdfa24q55q8jewehrj9sydd53fvkfz2j2zzgsdxqryx3dkr3pc3c40mwjxujuzetw06zvwc2qf4pz2chyhywcax3rv3ztdefhnmjvyruz4w037zqta9p25gjhx663skgkpqukpwq8muzjv47ycj4vyxu8dgprgeuxrrza6a9p8fl3yr43zrjs0tr55fyuap9qkk648c7089gf6pzpl47q6h5nsczqf3auk04zrzkpufeegrwy5udzf8vw5qukukm0xsvvjvphs8dgrm58gljyven6au60f8v2fc7mcz62q93c7j82yw6kvkjzvqkcquz22wur5pwerhrrqhrngfsu2rcc9xheqw7383un959xur88n2zdv58q2uzkxwgjtmgzv02rfyl5xqvd7yvhnwq8yfvp4j0mt5ahzj7u9xlrkr99yls578ejycvx9zutpzgwusasp72et7wtqq49gga0zg04qar94n6rtdvqtrdq039ns4drm0y2u3p5avszqw07wyf4a93c0lxpy35xethus67wj9lcw2uue92zc8v88czxqfwtg2xgjfdthgj9erggljc34s4wspwhuqfqn2qptsgsacfj8kkknz03cant6ctjkc5jw2ufvvlt5gwq3g5skem9wquvqpl5csd6rpy2qsljj5j3qaqj6w5u42xup9nraymd47w8fn265rredhgkx3c8qc0x74kgh4d5gu4rh27fs247pwqrty7xxnu3vmeu529ucxvfwztuxsgd7qg4m0mjzec2pg4ykeqna6kw6rs3unctfmzhdpqv3gqqmcch0dnhmv2ykd7u0g2nq3vge6f7u7sq39mm54tqkhvtkyeh3d9tw4asdmwcklykq9cc9ykslz62ecsm7aak4xmshw6scu73ccvhx2yn4km6z7hlk45q6va7ycc4uhcuv4tpny47xt3sqq2l68yfvkq2g564dc5vjmpfc3kkk0y6x7t5wc9mh9tckry02vyv333zg0nn5wdgx4e5k6vtj4tpjrxqg4v8e0e8z2lxdwguyg6sle7t4nn8peg6gd8utt0sjgar9sxxc4w8uassxteak9dfja7h8cu4yxtyjl2f264tvupme9j30pzd5dq7ptrehgk4npeftcjmt0305dd6nsaw988uk0clhk70vxccy9tpxppl89nhpesu7wfw92hqg5vw63ulp5g082ej7mez9jlvdgsx36p4"
  ];
  meta = { city = "Singapore"; region = "SG"; country = "SG"; continent = "Asia"; postal = "139963"; };
  interface = "enp3s0";
  ipv4 = "194.114.138.187";
  ipv6 = "2407:b9c0:e002:25c:26a3:f0ff:fe45:a7b7";
  ipam = {
    interface = "dummy0";
    ipv4 = "23.161.104.131";
    ipv6 = "2602:f590::23:161:104:131";
  };
  ranet.endpoints = let fqdn = "${self.hostName}.${lib.blueprint.provider.domain}"; in [
    { serial_number = "0"; address_family = "ip6"; address = fqdn; port = 13000; }
    { serial_number = "1"; address_family = "ip4"; address = fqdn; port = 13000; }
  ];
  ranet.gravity.prefix = "2a0c:b641:69c:9230::/60";
}))
