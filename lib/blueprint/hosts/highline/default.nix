{ newHost, lib, ... }:

newHost (lib.fix (self: {
  name = "Highline";
  hostName = "highline";
  platform = "x86_64-linux";
  os = "nixos";
  provider = "neptune";
  providerName = "Neptune Networks";
  type = "server";
  tags = [ "router" "ranet3" "prometheus" "loki" "csp" "ci" ];
  age = [
    "age1qvcaxsqwqf4cs83pc646w22g4kq44xuvj2jvy2g3a67pjem2cazqn7x0tl"
    "age1pq1jgux50whvetz0nx6yaj3s92c4vrsl3u4sdtln8teazps6cfrfa7x95xvykdwv60f3p779xaqrva57sty5t97xqgvh3ek92zr08cf7vn3hymnqrla83f2ak5uqm6t25yvvvu3wrud5zx99s568qu66h7ug4ptwyufe2ng63ar9cc45fhe44080rxrkmrlpvslelcjvwq5qce9545rufyskcjwrnftu35tqzdl9nyjkrz7yevgg2yg0sp326xxrw78zgy7nj3nwg665garvjq3vyfln98te9n7nwj5nhkye5k74p70av67s2jtlp42pes9pfldk26t0vyge33jd3gkusac2lmhxr007hzvek3fdh6jga2rd84zkuyyu626d9vknyuc5rxffw3pydqyp3p79yzwfjn2tm5n2f689ygqcz922fglpvugcdl3tvr4vg0ysvapc6jmtl4rht2grycajpf0rs9zkvuegxnm36q39yqnpx6jpz8nhpucgqtz8eyfr70vgyrnxzef5xq8u0r358cktj23wtdzhssgk52j839pvdakzgc02dacc9m925jq0nzj9umr4jmfymczkertsz3axqx84nljd033z8pyndsa0gp99aujnk6s2mcqg79hz2xtw4gx9nfn0x4r4e92fvtu50945vqt0xskk23sh452vchtl30vvpytk44zdpgpwf3mv7xdcpla2cwwrmneyscty4lxpxt43d45geywklsjx3gg3zv9tjn29xm04x2ckyqu8lg5krnptvtjrd9mqrrj77w2c4yj5palqmxwn3wua6rgspy9g6t53z9cklly3dzg9y6wj932sgx63emqh9pes6556h97803cskeep04yxzw3ua4dfu38kfnv44tev496pvkcu47q00z0kfvcs5t5zg3gfdqs22w9uydzpupyqew2dwxtsnul6hxahkurfugmclep8rh28rn4g9yaayvyna2rptl4eakz3xnejd0mcwyhxe7y62tudt0ucg5vp2aat89s35t5e0t5xqp4wgmmmfj84gnmhlaqhrhyw600tq7m4drvpl9gpsprqyfvsyq0prtqewyr6kuvqxkymvffntr4rt70u276lfse8a6tttfcj5mfksyamx4vpwfnezfh4f844sk58plxvuhejp7pzggcfqq86q88sm3tfjs29uvgnh3ev3fgyv5f9t6xwsc7tkztuersd37vjqmrx9h4ucmq2k9540umpq3chch3z6v8245vddjtjwejqjse353rt8z0r26crqam4gn9zz5mqlvk50pg2zf7h99n2rz25g45pqat8xgwfvuq0ztqduyud5prhqlmd8macz2nm3u2fsnglj2fgkamqd2zhfuc4udj6e2vajss8a7dqckjkcwzpd3svszy5vet4gx4zqg6xjfyhyp3vtutx4avslxr54ka4j83f9cqskuq3xt536y9zaueyumj7qpjec6ve54h5pg89reruvzzr9qxf4nfnpy5tpvqcvvr8p39v272jg5q3g7c9p2sr3cryk0us45n3j5tgpefwlyxt3yfaqa3866nt2g59sacvxp82jalhvwuv63kqn4vx2avg3pae8gm620m9gjt8zw9f5euz5s3x6cgyfv9gvy5ygchftpgw88sgfzll8yp445z034z7tsvwrmmj9502n9lkqz4cj9e0agvq2pv8t0vep7sp5yd4yryy3c3276q5x247er32aulhae3cx32fhknywatp3e9zcrldy4ml07jyzcjttkn554hqqp2afexwx64vz0l2ya550q42etfy5msrj4s3q27gvae8x7jtpjjx8tpwkhpqgx9y77fw2y3rfvchne26njnxmtt0sntee0ka8r0wcaemuak0sz56m4k7s7rvrfk2udqqsa3auq8xr02mkjv6ss28gnpxq7s"
  ];
  meta = { city = "New York City"; region = "US-NY"; country = "US"; continent = "North America"; postal = "10001"; };
  interface = "ens3";
  ipv4 = "172.82.22.183";
  ipv6 = "2602:fe2e:4:b2:fd:87ff:fe11:53cb";
  ipam = {
    interface = "dummy0";
    ipv4 = "23.161.104.129";
    ipv6 = "2602:f590::23:161:104:129";
  };
  ranet.endpoints = let fqdn = "${self.hostName}.${lib.blueprint.provider.domain}"; in [
    { serial_number = "0"; address_family = "ip6"; address = fqdn; port = 13000; }
    { serial_number = "1"; address_family = "ip4"; address = fqdn; port = 13000; }
  ];
  ranet.gravity.prefix = "2a0c:b641:69c:48d0::/60";
}))
