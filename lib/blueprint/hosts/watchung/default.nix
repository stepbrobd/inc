{ newHost, lib, ... }:

newHost (lib.fix (self: {
  name = "Watchung";
  hostName = "watchung";
  platform = "x86_64-linux";
  os = "nixos";
  provider = "vultr";
  providerName = "Vultr";
  type = "server";
  tags = [ "router" "plausible" "backup" "ranet3" "prometheus" "loki" "csp" "ci" ];
  age = [
    "age1n82h979rchkwuqs7933uhzsn5dq9w2km6uw26ryd353hfh3a6c5qhxere2"
    "age1pq10a25w5npewet4dy62p6wpwy8wwyz007cexlst95apxf7a7c2l8uf3mj6vh3cjjtgr930m9pn54jhmqlc5873z9zl92626d2rrdzulpkhjkqanwyav3mwysck5me979l62nd6jrlhw4vjhycjz4947enx8y3zvra8mssqq42dekmqvu68en02cwh57kxv7dpnfwuevqnvpkv62ygnmt9sy9ukpm5tr2lxd0dr27jg5gw6kw7vxrjm56pkzwza22jwz2r26nra3n43q2ac9h7fh9xdvtyws2jk4rv2mgq9rjx2kp0ecx7lp9g60243zecy2xfdd9kjkwxxnxv0whgrs75p3tlzvlqe9qzwp5r06m2r5mxre5hprx6h6p2pyfr2v7ue8fz64utr3gv2npxpw7ahrfeskac6jm94pdd63wyy8j48wnvh2sgjvf3vjzflk9p0w9e92h5zswnhfsupdvlvpqjp7zj2xeq8ggm3ym3fergtnyysnn92sj4ucfp3zuqxwdtvj902pqvhud5rkve5jzq0s0rhklqu5qdgm35t92ycdun254drpr9fg492myktedlg9sk9rymkfqfdk2cdfxm4wgmzj4nqx4zxhy5ghwn46t9syw68dv8qqfh7xdvg7ktd02c5gz8rnqqxv2w5pt8jsk52pxpqccxuklstqr54dw3ka340xy2cl75yymf7nxk6kpud96wzgxgqm05qxa65nzd9vwzxmxz772d64xt2t69trdr2s6lrrgtafx22ywkrnn8zx8snyja0j3a9grvvh2qr25uz53texk7shz947mv6tl52f02y4g2xws5exjwvumd9pl2jgt0zh2rwgved24yu6zvczawhgc624qf76kqv2gtqhq32jzcqwdwg00s5a97aldeyg3dgqympkzpg00rmtpg8sf5x4up2y5t35424hv263wqdp44l0sxpw053ht5y4quzes4dsqp68uft7059x8p8tpghp343mppmc4ju37cc03y29jmykuuxsk5lxvu6wyg5vdfy8wz79gyyh4d4hjz2gr6zqcq0cmrwg4pzu9k9sd94gz538qtdcwwew20a7apra4f4uk4jq8q3epswu3fz9lxd26y8gax9hg4knnz4fzdt92au67gu9etcd8yl528fn376qcphx9f944chsy640n4flv8hkwfswfszq7agz4zjsddnfd0kx6fndss8l99sxfqh8jm3fpsewgme75ahtukydmfqy8wczfy94jmfqnmhplehz9rz03vx8jwgzks9z8vr4d8swusqv0t6dzes97pfgh9k9gez5ukc3d387338pfqyq8dke3jcec0z4w4kyc2ymkprf2ap0mq42ukck54s6czm6f5cqd2s3cv4z6vw9dv525vc0zu3wjrxn7355ypp5tvgs2eqkqj4pur545rxe2kj3swpkwcfmwv74vs2c05nvxvq0zcsu6dx6924yvyfp5cksk9ux0h0c9welgrry7ay7hqc85pscqjygvwxnjx9jznkwq039xnzc9dtlzmew9r3k44e6qrjsknaz4hfsej9rjdyvea28xqjgh6dy0vvquxv46ue3ltjhlwsq7z52ag9rflnyfnpeesgd54vwjknycxm0pwdknyaqhm4j7ph4n0hjc372465zn9nyv6n0253kqqts4r0s273zugyjhmc8923qzrdx5n9j4ywhhz6jkpgnrsu9j9jp3wq8dme5zcvdefzty4gsxfuc2y06ds2lum4gj2c49qkxxd638fqycltsrqfsgwycpz440pgx2h0fsmn48yntzf4535v2ptmkxm2xzjay5m4lxjllklsmxvrpawlyrhqf2kuz500l9yzz2plcqx4hkgfvpw6p87ppysae3k8j7emunsg2jmye2573tlykxcvxkjx0255mjfx2g62v523"
  ];
  meta = { city = "Piscataway"; region = "US-NJ"; country = "US"; continent = "North America"; postal = "08854"; };
  interface = "enp1s0";
  ipv4 = "66.135.16.235";
  ipv6 = "2001:19f0:0:8159:5400:7ff:fe0d:aca2";
  ipam = {
    interface = "dummy0";
    ipv4 = "23.161.104.147";
    ipv6 = "2602:f590::23:161:104:147";
  };
  ranet.endpoints = let fqdn = "${self.hostName}.${lib.blueprint.provider.domain}"; in [
    { serial_number = "0"; address_family = "ip6"; address = fqdn; port = 13000; }
    { serial_number = "1"; address_family = "ip4"; address = fqdn; port = 13000; }
  ];
  ranet.gravity.prefix = "2a0c:b641:69c:ff10::/60";
}))
