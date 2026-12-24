{ newHost, lib, ... }:

newHost (lib.fix (self: {
  name = "Montmartre";
  hostName = "montmartre";
  platform = "x86_64-linux";
  os = "nixos";
  provider = "vultr";
  providerName = "Vultr";
  type = "server";
  tags = [ "ysun" "router" "neogrok" "ranet3" "prometheus" "loki" "csp" "ci" ];
  age = [
    "age1j96zq3g2u9hq9urmt74xm3zudsmc730t6l7j0a8fclfnhnx7zewsunhrkq"
    "age1pq18pynkm2kx5ugnn2cpf6ep5s4u2g6nytg2pe85csy5xcghqc83k4h4q4jjatce9e5t2h805kf9zd6nwa3js7v4nzn0gmhr9cenze9x24kn032rpwkyhydp5cq8t5tet4k0zajrvafmjk377je9xth73hmqzyknfm2saq4u39w7zgglewusyrqes55e23zcernsm92envfhprz2zl4v4zqv99kwhnrry7j5p82s2lyq4n8q8ygtxdksrl5p9upft9m8dg9y6dn3dv5yv3je5hwz0uphzpwa347ykxfjf7942ndk7av4y439yvkm778anzhhy7g8ztm3d8r5aushl72mjyfxagugjkzdj0knd25tfrrz2wpdlx62qkajrrqt4adx85j29nxfyay8vghj2ftxxm236tqv5v428p3kth574qeayynnxcvvc85wf8zht3p4zyakgahg0vcghdz2c2833smvmrv7fewq8gq3rkxsss82xf9f3qw4qnxsa4cxju2jnw79v0v2g2gvgqn5vg3x5vu2t7k9j9y5py8dl9ja0e4rc96t36fft8apjprz395t9c9c6p38ftp8n7k2ny9tpgr78dct79uweyf9fhdtqlnv2m766ptsyhg8errk7zm2cl4vh92cdrp7dgffkr0wxyt08xtfqylzfnu3qrgz6dvp0ewz7kdjdy5ch5uy3d9dgstwpjkx2qv3czrmjgq6ny82ylpckmw3ygxfc2ht2zm4k7ygylphyxgnv8cycvsj93z3z5rgfgc0qvn0sz8hkwzuvrvd5dg9e8zy2tvkjvefkufgapef6pxzhh92wsmmgzznhyut5s645p4cc7qv2eph3eespfju03vv3kufkz92fx5u55l6swdzechm32hj3ug4p2wc7wg4735rgeqceu84wqvf93ryl88t7rcz45ka9szqsaasgr6gs6cw532eye85mlnpln5ryq8fzhjxxk28wvqr9fv4ssggnc8n3ts0rzkfwymh8jgnk87yem72plvyyuxjr9qlwh5v06mq4w4cgwm9jqerrarxtnqwadqy4zn6qrcxp4c6cppw6kq302vx6f5n3994cc6l66uy7zmrpta4v6kka8zaryz7mmj6ecg3sjx4tyrmgjuw53nl43x5nfgrfnkxnd0270lzu3e5he9efqhw7aawvje59h2zzpg22ymawv2cyjerjxd9spnkkjf9dsgg7xctstnh3k6kxv7rcgznlzzy4nrfz7tc0m4cj46wwj0dqn6t6zh3pldjrxxy7523jgdzferqdu2ghjqnj9993s2035syw2nkw9khmnfgzudpvj9v2ejnpueszvs89ghhvtev3mtyu5emsq3tadpturn3qarj2wuayj6urckj2rgpg2d5ge3fg8y4aek8mssg37u5me6cn74zj0kw7pyltmsqgtmwwe5p85lnpgm6pzhpas9pe2fd8nkhn7r99wucqpcc5sz6pug33utq9eezwmzjzruw2vfzgej994pkxtaeq4ut53deuw86j42r84hej27vsq4t8qyl75yap3yhma7edrukw0sytqpzlv4e6tj96uhjegzx4f0k9ckee3t33yud4a7e2qhvk4vwyz2kkagx2jhczqzrred42ta3jf3tgetsqxq90n3g38rtymlxkvz87n2vj58tyx8edvc5usqfj52d0syc6mf3zd9q9dru4lnzd5w7rry7z3hs5rgjwakl9tjm8p8lnups68vxtfwy3zn6c43u8rnv6jjdptqh9l3qlf2jq6479g2q9fp3zrunlkfvunm2sxjr7t2mue3mxfkw0wksuspayz03qsu8uxtd7gfdlhdjhtm6t6damfdt8z8k5ktr94h8nrjhkpa4rvz46xxvwf4p9txq8su2pjr0jqvt0axskq9cn2drjgy084s9gukzqkwx93a"
  ];
  meta = { city = "Paris"; region = "FR-IDF"; country = "FR"; continent = "Europe"; postal = "75000"; };
  interface = "enp1s0";
  ipv4 = "217.69.1.195";
  ipv6 = "2001:19f0:6801:f5c:5400:7ff:fe0d:abbb";
  ipam = {
    interface = "dummy0";
    ipv4 = "23.161.104.145";
    ipv6 = "2602:f590::23:161:104:145";
  };
  ranet.endpoints = let fqdn = "${self.hostName}.${lib.blueprint.provider.domain}"; in [
    { serial_number = "0"; address_family = "ip6"; address = fqdn; port = 13000; }
    { serial_number = "1"; address_family = "ip4"; address = fqdn; port = 13000; }
  ];
  ranet.gravity.prefix = "2a0c:b641:69c:eb80::/60";
}))
