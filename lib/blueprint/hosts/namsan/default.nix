{ newHost, lib, ... }:

newHost (lib.fix (self: {
  name = "Namsan";
  hostName = "namsan";
  platform = "x86_64-linux";
  os = "nixos";
  provider = "vultr";
  providerName = "Vultr";
  type = "server";
  tags = [ "router" "ranet3" "prometheus" "loki" "csp" "ci" ];
  age = [
    "age1xdv9wenaqszu3rw9kzcf3jafcp82g89k9ftw0e3xt8v4we3nj50q4fm37d"
    "age1pq1f452a2qcvpwkhwf24fvmusgv8pg44q9t54e7qf0a3wr6xpjjrcpg63s3da8vw8ayj7tmxwj70qfzqts8fjx5yhhrykghswu6uwamy9dczva0cmq8cd966pwd3ajey7gzdd66j2pm4qnxfxvynp3udcrte4kg00pcp3ar7ymyxjg5m98q49vvh9ughyu345rfse72mqsr0stfzawxxg3wuxa6x04uu4kj8zu3f0ujmgd834cc7494zpygrzah0qchzufytvmgx4ah8h38d46lk4smpx563pvxgxdcwhr30d07kfvcdgwwr69j2qfyk79rd387vkayp3j5sdxyqteqndp2rzd5vn082en8ulzlq8c5a8z2eww9y90jf24rw750uwgclsq6d5h33z95lwz658q28p2kg9an5pzy8zm3jcduh7asqtnnetxsygg58z9huc7a0dz8j8vutwepp5a43pdk9zzn4gfghcpr2xamvwwscdctgx60ukvulezjfrhstem5ef0jj6h5l37fevuzx3d69m6cgq9fkxhcp55uwm5szln50343crh39xpxap5yehqg76ffc87rcmp30jt2ppyrs3vnzywr5v56swg2kp0qtephrhuvkwvcq3ce89k59sgspcsmr2nxe72jg2jcr2t00dg6efmy24tytqf80vwpn3qez4kqzqehkgz4nvkkfltzzmg4ffyckpd020j4m5r2tmtknwcsnf98pyst0zajkdxe358x25hehg2ncwpec7yg0t3s3vm3htsjk6yprxgzl7d5uku6wxx3t8yqcp0x2mrr0yvjd7j90vz0ex0stg4fkwff70qvs0kep2rpgn8s9qt8yejgskcrcu39k6qqyha0d2plv7pyv2wvqtkncjz02cx6qzf3xsdg6j68l2wmcufwxhp5kx5jkgeexap6c8r82pxsy5nzjdkd5up50e9gw7gx5fxyyzm4gcp9l6mdw5fk0hlg3kqfs309sv8nc9jgamtuur0xnp6qf0kx5wyqvf98dm4zpf9u5q3h0t5ew5n6knr9wf63caggjfvcf0dm54ksvfjggu7zh4zjvdxhewpxl0r366ptscqeu5p4fqvztjp72cnwhc2jr7scawnttk60fzszdw0edps88pfhfrvgytjh9z75997m97qmjmqgz3t9yp00zv9yujaacdjks7fkzzwjgz3vv7ynv5l6sp3907y6dqsy8h4dvaadeptj7tza8e6y4h75kmxhwtz2r9kg5xs9j05jmp0xcc8dh3dqjwwxd5pra0fynjzzs3c5sj2a009stxs9quata73tpzqqypndget5tujskfg53dfcz7ms00slkp4pra6ltmmv4x5c28vapglprzuxskfn93kzsjy589gpk3ja27pz8pvgnh78twazcpc6pq0r0dtzksm2s32x86s6t2jqrpyny4edhsq2fu6na9mhp5lu9skxhxsedqxrr09phypxs22uc2h3kksa7k3ccsxf8hq830m30wl87zdws75hpustu3lj9ngm5hmk2hq42v50c83tmv95ru2exgfe909g8xr5amvydvxrqlm2nfyeh2wq0qr4t75ulthxgflwz3a4wssw04qh2f3ydpggyaja2jxzm9dp2wqefjkg7q8fzsgg9w8v9r8na5nt4x5u5s6gcjkzwma4w5j7czkwwds4smwywc0cfzvhjyhs656zwa4uw4rcslj2qtcns8xkz42sx3zrkzj5kjksqjhthfk7kcnjee6tp3kx0zrrctxe0jue0qz7vme2vp7pfqdzhtaseyj2rev4d738ttg5pu8a2tfg7kr9exxwdqpn0vsl8v5zfkvf04w9wa5mevummshjg8zj0nz5sulxqzh6gyyfeah6javg0e4pfh4526cmwjcyzfuxv23l3msl3v9vqxqd25ud3ek6"
  ];
  meta = { city = "Seoul"; region = "KR-11"; country = "KR"; continent = "Asia"; postal = "04524"; };
  interface = "enp1s0";
  ipv4 = "158.247.222.209";
  ipv6 = "2401:c080:1c02:903:5400:7ff:fe0d:ac22";
  ipam = {
    interface = "dummy0";
    ipv4 = "23.161.104.149";
    ipv6 = "2602:f590::23:161:104:149";
  };
  ranet.endpoints = let fqdn = "${self.hostName}.${lib.blueprint.provider.domain}"; in [
    { serial_number = "0"; address_family = "ip6"; address = fqdn; port = 13000; }
    { serial_number = "1"; address_family = "ip4"; address = fqdn; port = 13000; }
  ];
  ranet.gravity.prefix = "2a0c:b641:69c:1940::/60";
}))
