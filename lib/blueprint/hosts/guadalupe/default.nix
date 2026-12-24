{ newHost, lib, ... }:

newHost (lib.fix (self: {
  name = "Guadalupe";
  hostName = "guadalupe";
  platform = "x86_64-linux";
  os = "nixos";
  provider = "vultr";
  providerName = "Vultr";
  type = "server";
  tags = [ "router" "ranet3" "prometheus" "loki" "csp" "ci" ];
  age = [
    "age1aryy8pzkqz9f0vf7kzj66tqw02rwqw4sfr3nkryk50qsydvwdgqs4zdr72"
    "age1pq132rgeme68q7pn2p75pl7futlh9nrw55ts5fgp8wr72l99t99gkdnrr0q2chmggnzgej68s2c4deta8scd7590z7xzuvrp3c7k3jktcjteq750296q6nptyypgmw83zgmk69gds0tycvg59fsmwe5mmqygf4cjsslefar2xv3canu5qp94mrfztcesws2wxgapq5eyx2k8rk55dv73gwyagpx26dsudnsfvj7vsal9wa3sdtlxay5k5mkytwm53a0qgcjyqavyd2fj9meqmgw38587jefcamwhcw23jtfxjcly4eg4fsswqsw2u330qe2pcgtkx2jcnyj2dqhzpu9qm6z4vduq7ck3dquz2tqd39r855npz8nkrj2semg8jv2gxyeh7tyd648vq05kqpzr7tyhgay2dmx0e3evunrmv94u77275gsu99kecyst9gc278kww98stdvykpcpmn0fzsrnsxwly59qf6rhqt83cj0h9pkefc4nud5z39qccyev6qayal3h3yc8mrlemtevtmhjqwzjuu3ss2tg2pr3m5j4cnvthf7kvt9qdl7c44mfl7xgnng2v3gq8kfqc8c654p7jygxtvy0krv29030d5kgjt3w9rsx0wnkvvgkrnqjplwxqmqxc9s3w3qx752hyx2rnzrtp7905rg0fn5xsx62ucjgq4wpus236962d4j8y6dc7c8g6t76xs9xryypgk9qsnd2vjr2eeuev4gzmr6wsf984lexy4crwgm5pcfzpkzcl6nv0lzrxxxhn9c6uk0plrvrfd20mzsk8533xypkqxycd78usppk3swxd067k0e0wdq8qy2j4keeg80tx7zl9mvf3gq47zhf2e6kscsw2hk8djc8krdksvj75fy88m5fp9rww3mnq4cac4zdgd2fd3z3vt330z9cegdfhv92tp5j8kyp9vuu2cr962sdh3fx32x5znr3j65dzdw7unpnnd4aygs8002yle6jry9axerpzynytxmq9yy2ymk9qxlaxyq0sxxt5nfvpe45h0430xhy9pnjhykna7eq5cqq3n0afmj0denk3tvd5y6t04tq0mksy8uad9rhx9uvkt6k8jwqgx6yu8yx6vxkuky2x6myc4fchk34qx7zp5qvn5fumph0sr7g7vypsmhx4d9rtd2wwtmqqkvqw9ylp38d578vxu4ahp4zs9626mdx78yel9mjhyf2kwsr77skx4hc98ry5eyuzmtvlpkdafsd5x7y5jxpq9nu8u6ty3u2nk6kuvasujl4eumm72srgvvd85qf3d56e4dcrrl4ygrd26xnfea9ysmjymthemphegzju86hrhdjw45ez767y5jkhrn3dly48jyw6g80jjeavakq05jlykqp9f9vnt5agass4mrcnvnrf6540pf3xvjqsrtddy0z996azjjktvpfjk4cjtfu44xc96mnlupwjk05xpxueawm7u5egff0gfz8tujw3pnu29dy2djh7nfp2umw6pdwvqrvuj7my52uk22v3zmyvw5wupvaw75exy8us3er4unnhlxvex8zcru64q36ytv94gqjqskv8n9x5cx6cpw9g44fjfmshfttpsdz9v60dr0gujywlu9rvx4yyu4qgnyw7kwtp3n5n2nr5tt24gdge4ccqyfrzjzxvqpw999jax0548sxka0dmsu3k6jtssf20692sw7yd4pl64j3pf5w4nvense9qal8wsmt0uy0e4ckmhw25ewpgpvmpqyjrrn2ufztzyl026skdsnq92kgseesml5gw23vmp7fq566j5kq2kxx5xgdawv3n3et3xk9unyf6l5txjz760m9nv9cjz3wgk2ycwfer93m8ztp8kukx2zmkt3wtg3lt2585v36wt4uzlpxsrllrc8rl2q0yfzt8u534nwn4twr5njnmjm"
  ];
  meta = { city = "Dallas"; region = "US-TX"; country = "US"; continent = "North America"; postal = "75201"; };
  interface = "enp1s0";
  ipv4 = "45.32.206.238";
  ipv6 = "2001:19f0:6400:24d9:5400:7ff:fe0d:acb9";
  ipam = {
    interface = "dummy0";
    ipv4 = "23.161.104.148";
    ipv6 = "2602:f590::23:161:104:148";
  };
  ranet.endpoints = let fqdn = "${self.hostName}.${lib.blueprint.provider.domain}"; in [
    { serial_number = "0"; address_family = "ip6"; address = fqdn; port = 13000; }
    { serial_number = "1"; address_family = "ip4"; address = fqdn; port = 13000; }
  ];
  ranet.gravity.prefix = "2a0c:b641:69c:52c0::/60";
}))
