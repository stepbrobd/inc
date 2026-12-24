{ newHost, lib, ... }:

newHost (lib.fix (self: {
  name = "Butte";
  hostName = "butte";
  platform = "x86_64-linux";
  os = "nixos";
  provider = "virtua";
  providerName = "Virtua";
  type = "server";
  tags = [ "router" "ranet3" "prometheus" "loki" "csp" "ci" ];
  age = [
    "age1js9g9de2g2hqtzfhaepn9uff3n8f3m0xnkneyslsd28xs4pnmfxsuvthaj"
    "age1pq1w9ssqvzxrj7qvdyfggelckuc3ksueu89z63t9rss996vua9yzx2vvma5eyml5l5ejc0se4t6eq4e5j3zfacwg99p0npfpkskl64gqp7ykp75cqm6pwuuuwrt3hvqrarqd8nck35z8pwt8jjx9ljy2xu8072qepa6ysan77pyp5vu2kapx9p48jhth2v2y6qladshhzlvtg9w9ycdu7ay6spya7gk4f8thq7xcv9z9sc4pe60facc56wz064hj3xq2xy98jy5e4248fhuxyu92y2wdzs4m246dczvzq94dxrcdpjj2davy5wvt6avaj4zzewr3fyjnqtttrq955ncx4smr3fsp32924m6yur0k7smfuyqyd63jvpau9s24dtuk0tppq5u33yvxa4655jlaashmcvgry7mfurkcae9ueqzs97d6r2uu3nvq7j5sk26nwaxfsjc5nyup5jx37am3jwrj5t0ueut6us2g7lftfzyc6rtdphl3vdkfavgm2hnh25vk025xfm47d98e965xzv2gr5wy339xjmld6dv6hyqk27rj2scrww25ajqqh25x6q9qkjned6u09aa9w9hcy6ue0fthu43px9y2h0hnsq4c5fuq9mcc4h6f0yu9tukysw9spyctc4jym4yhq5sca2q493t3rxq75tmyw629syzqnnn59cx54vh3ndk60sux2w75qsfmq7cgvf656uvrxxnjx5h4yscxd64v5nnqpuqye3jjn9mfv69z7rh0ww066w9z7pj8wdu5tmdljsupdtqydv8kls4v4ylkkyx26f5app0ase3vc2cpcy6yd0sv2ryg2r3zwwt20p6xuxfy90wldn0jgqtl636kuhehg4svd0hg6htsvr5cn3g5ewqz0gsgcnp8j535xz93gtrz343swygfxmcgv726q9anng57p3m0un3vmdr2f88cgf0n6a4yr7n2fquj5fcqs70v3d9j2mv9y65jmz4ds3ff9p0nu3jkecyah5cpkv02gpez44373t04wpnpj6qwgn9yhc8m3gtzj9tn94nffzp0c57x5gtux345wxz7r6srwg2faf9wxgzaw4tzepa8s69kq3jerh7kvpz4pkepk96pt2kwls23g6jgel24jxpvmq2h5y8elu623pzevnp7k9ly66jsgt3qna6t634wefm3vsmxet74eus5u8vkt5t4tpmtsrkw9jt2xf6w4nt0cn3ktvssuu06gtq9dcjkh7ntrdzwv36ad7un2ky3fkzdz45fxydd34fvyx5q8z0kygja5p550tejchjnqmyqzk2wq6nhxnuhtat99jhgghv0ye670dunuptpnz64y624gymdyr9zsestpvcdr06qdexkcuq2j4e7vqy29vmjas7qx35cdnczpfrmpt2kcsc8uvsy48mu3md89m04dc8a5dypkn3kvg5zsxhr5wxvpp582y62ts58xm6qkapn353qkf9yv79swpvtrsrk9xt9us82u56734xkl894xrhvjm3qsrg3pzkscrhpqchsud4u38k4kwvpl6f3g94wyzpwgqx9qywrq99fc7yc9n9tp474gxq49x0v4y6xxf9nff9rh2hca3ycd9va5377cetd56cd72qy332dxd285sw5uyjl2epnlyfz5hp8z3psvc83grq57u5f9pz2whryfmrey55sp3rwe0nwsge4g9q3j0m2wd232quh5gs2ervcasxpyecg535q2rj4l4y966fkyw5egha4um84npgv26zqqm0xv6a3gedcyxvpwsrfcufc9q8qnfday8gskfg26wgygtze7yz5c0luuyqdgtjgumghe833phwuhsa7cqkgxj4p75k290y7257gzys6jujn2r2fstna0yttdw3afgk6gtahlnf6y3ddvx7804mzz4rkuy8sy42qg98reqy"
  ];
  meta = { city = "Paris"; region = "FR-IDF"; country = "FR"; continent = "Europe"; postal = "75000"; };
  interface = "eth0";
  ipv4 = "185.234.100.120";
  ipv6 = "2a07:8dc0:1c:0:48:f1ff:febe:1c6";
  ipam = {
    interface = "dummy0";
    ipv4 = "23.161.104.132";
    ipv6 = "2602:f590::23:161:104:132";
  };
  ranet.endpoints = let fqdn = "${self.hostName}.${lib.blueprint.provider.domain}"; in [
    { serial_number = "0"; address_family = "ip6"; address = fqdn; port = 13000; }
    { serial_number = "1"; address_family = "ip4"; address = fqdn; port = 13000; }
  ];
  ranet.gravity.prefix = "2a0c:b641:69c:2900::/60";
}))
