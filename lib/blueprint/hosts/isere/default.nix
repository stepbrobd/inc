{ newHost, lib, ... }:

newHost (lib.fix (self: {
  name = "Isere";
  hostName = "isere";
  platform = "aarch64-linux";
  os = "nixos";
  provider = "owned";
  providerName = "Raspberry Pi 5B";
  type = "server";
  tags = [ "rpi" "routee" "home-assistant" "vaultwarden" "paperless" "ntpd-rs" "backup" "ranet3" "prometheus" "loki" "ci" ];
  age = [
    "age176zkrrgc4p4r49lm7aeck633t3xlh90dqwzqayqe0evk68q7vy7saacjrv"
    "age1pq1mv3ky3m99wcdnw08d2073yezz7sqzzreecmaj9tqhn9y0yu9uxycyqth5tr3xktdu2zgz9mmhsj8avn9htlfjksw4ykc4w3ml05krhmyx2tv58rdcrq5wtz9efrjmntk20mtw383t2uf2pa8eqcfgpsnj9ns3fmpe3cu3saf8u3pmrdqnqslche4pscavekp5py2wwu89eg5nw8wy2kuujjecd3qz3pg35nrftw7awg8axemsydvqqy9g273rtyphfl93eqnecjzjkrz4uzxsmnk4wlcasqlyzfvnf722ltxnwsl6ku8yexpedck335tvdhzqey8v55ve5mcjfdvh6nr0zzyzg05lxneperrx0dmvwsmjcccdqk8qugrdxr9ueghw5e8vuq3hgxehnz8ufecquaczpacrk7hzl945kj5vschzqs5xtgtc6gn22afga4wacqjat4fl8hpp3gwyvgaejt52jyvrr6htqfuqtlkkt5zt2nrspefkj4r5ueqzpwzg56s8zy5h7f0q3zfe9nt8765gt7ywk9ma9zp8prqvq3vr3zgvl6d57tdnurkzm480djcpp4njudnepggfd3dy9sudx4nv7jwcvevck8c89gap6rftygn5nddxfvt7uuvuxf2fxe36tk5z6y8sp3usetjqu9jtqc6nxc60jxnya35xjmlgqrp5t22ddfsgd6ujapdp3cpkd2slg2rp2qcwh609xfksed0232tgeym40xxtmhtnffc8ych4z3ula46zsvp8egpve55z740r2mznwnnsmwtferxfvn463xp0dat5anfz5u9qpjxz0ymcvm95z692umxsakmw3jkez6m3gxgs6r8602qxmwpr4d5xvc4u3glqmpqmk686uwhksaz3pvhafr0ny7wvpazl4wutdzmzfyh5y4z49sc93k2e8u63pwqglkzaz2hk5evm52sa6pyg929k7d0gpky2hynk8d5ckrgs2zptymkm9jss6qfwm9gv5d9z7jqcsxj7quxfpn4xvsgnzzpr3982yxsfj0w4key7t9ml7sm4we0f3na9s8cpxx8lmzsg0a6d3ytged85jlrmfc73h5z8xcrz5z5vphfx9ezqe2nzxvhkmwg4tvycacxv2674yavkzxpuyazcn26wmlgx63d0xsevle93q7hg7zxj2m49gzlp2mn0r9z0m86h5lucpaeh9jc4aq9avdvktszg5pm245y6zp843qaps4fq8g4jg2j929pcsfceu3tz2znpeup5m3pzaslcgmrazjzsv6tsgvrvhmp4vfrtqhcw3vm3gmkz0yz903fzgzh24ne4qsxjqq942wh985h5wv7wxa2eaaz9v6klyfzk0ypqva0qatagwuve5ucj30hry5vsnktrfjgrwddhvssgagcdxfm3fkmxvqchpfjhcsfmma947fhn8p2ppvqsc9mltrvjx7yfkecs8w2cpnmpyr389rk3mlvgmmpnv4gg2970y95avqcdvzgcl3m5pg9s7p64rx9hayy6alc36e2etmt0jr3fpar3ajnnau6sctxy25zv4uepswr209k6jrz3eej242uusm4xdulvffqve3cthyhp9yp0z6l7ew8j654v6jz0hwvzk52wjzdygqfa6tmvt03nzeet9pyhwy93amvn45hpqgnglnazy2wlx7n59jxs5jnldj4t6jggjtvvwse0gfe4tyg6ggty04vgpp42k37eja9ehz6zakht9pjgle0y3wjs7glk7dxpyt9gaxup30r9yd92mx9m0tstn252c7xc2tptw5rwgf55fmknhfxt86f09lty9g6sqjp6n8799727rq2s442n4vpxyg0xyfpx6cdr9wfcpgzqw7qxl0ne5t29utjawv93cagmr6kxf3kl0sttfsatwz2gtajljtn0wjxpusw8m3t"
  ];
  meta = { city = "Grenoble"; region = "FR-ARA"; country = "FR"; continent = "Europe"; postal = "38000"; };
  interface = "end0";
  ipv4 = "88.140.186.193";
  ipv6 = "2001:470:1f12:441::2";
  ipam = {
    interface = "dummy0";
    ipv4 = "23.161.104.133";
    ipv6 = "2602:f590::23:161:104:133";
  };
  ranet.endpoints = let fqdn = "${self.hostName}.${lib.blueprint.provider.domain}"; in [
    { serial_number = "0"; address_family = "ip6"; address = fqdn; port = 13000; }
    { serial_number = "1"; address_family = "ip4"; address = fqdn; port = 13000; }
  ];
  ranet.gravity.prefix = "2a0c:b641:69c:49c0::/60";
}))
