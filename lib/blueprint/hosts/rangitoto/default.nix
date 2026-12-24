{ newHost, lib, ... }:

newHost (lib.fix (self: {
  name = "Rangitoto";
  hostName = "rangitoto";
  platform = "x86_64-linux";
  os = "nixos";
  provider = "moedove";
  providerName = "MoeDove";
  type = "server";
  tags = [ "router" "ranet3" "prometheus" "loki" "csp" "ci" ];
  age = [
    "age1k4srr4uvgvxhjwq325j2pl4nnfu2en2cay47xka0xap5nw06y4pqwc0hhf"
    "age1pq194zulqvvdy7lj2hpjpk9tqse6r6vd7hq934gkvpyqlqnpxc970p83shjkw2ec27n49q0ekqmmxe38u2ftu6yv6wjlxwl3d29ynj99scu4q6syr2l5j42q5cyag2y3syr4fhgvu5stz92jd4mj3ktxxjejyr8v8gw4scp979ju478u5krduj9kxvvc5zpyumnu7xzwh6x4pemyfw3wfydfffkmjy4p2npg4gdhx0xpfjmrwn39xe57ktuevf02yjzfd7ntvdryht4kuapekrcsfxccpsk8892yk3qhymnt37mc03hx95dyqunrqqel7ctc4745edf2tpde9j9hz64p354p2zknyf2dw0vadn36g9392c9rrk98quz4jutcejgy2acsx9v0fz8ye85v6cxspvvdqqts8js5cwwc25hssqn55yx6gztsepz0720r2ejypet4wc6xnvfcgd9gel89f6xpgk4ak3u322vlkf8pcfvwdrwuq64l7f9ml9f7mqcsmpjwme7j4cq953ph7tknyq8slskfjyj8wqtpz3gnsc5yw06sptc55wfm8ycaeaqwvj90ywcggp05jucwgva0gtx0dq2xyj8rg4a009r9wgm8zykaknhpdsxt9pjzpl3pp4cx5fxgz68ud6c5vrtes0nrx3yne6g6kfsysnf0q7cygzfafqf27r0m4zxjuuqf5z4v3mfwmrg9xq50l2sxpfj37jnf8lwusp7h6aasn4rcu8vj3k0cy5y5skl7wt35sfhqsfrgw9wgsc2fvm90q270xtnccurtprfqw35u6h449s3g72utc4ezc2ekzdtk4p2jxyvq9sjjaekz06srg9qwgnywekrvmyfhcaqzvw989mr7ekpyj9d2trehs7ug6vmzt5ezc6kpjej9cafwnwn22hne3x89d7gzcypjkumul66g9dyrgwhqvnv23d57y3yrsufx7mvze7t7au8235403jnnzqus9v5tg26mgw27eclv349ht8c4z6yhqpma3ndq7cj4xzzauxkn3g802adlptu6au3avtt9xttz0haqmetjfzzp2z9le260ducs98322vcewaz5gwr6p79l5pxg0vckxvkndzejk47gewt0u4yph6ce3rrrtq53q526rykhfsq96eg537pzuqqdsuk2rfs6qshws8vyxq5z7q95ungw0v5xay8nu60slcftpp3lz2t4u4px7r2r6eavtaxlyakp457fxjfwd3xkgufwa8ew6j747sta4prq6rprym8k5h266z2y3eztgffsfy894uzd262ua0de7dq7qxgzprfz843xtfhqx3n6weu8sr4pdvqf7ypdtdv09nlqj9kwczmqzqmw84f8qav2fpd9udntedp8whrn9xzjlg6mqmxna2r7u6sxweytqv7vzff4gw2naj9y8dha4mckqpm545pesn9rfdk6amyf8u9vvlz32np3f9x2fec3twyx9dk2ts4qeqg9zcqmw7d58q87ek2p2jh548ajxurssnspkr43evg9yj7zss665p0hd353vy5mdx633gcnpyr09yp9cgdc7ghmzyy3yjljqvfk7w4e8yhcu4k6hmm2l2rg4wx64h9yfur0fdp9wk60erfh3dkjdckp9wt4dpt3ahpdlxh23ssw4u68jdwwm9gjflhc4dxenmtsje8sqmqedd6jjzv80gc0ffz2auz03a624dnj0540kp70dc4j92gxyxvn3pkztqrgezl5sgkv4j9vpclxc72kzx3nutqdpmt5jh08jk2tcszhzdpcy9n2lnw63h74hrpfkcu4623qtgkx74zy5n9paw7wpgjcaxperxd064nfpg4cu6ad78ulmdxtt53332fkuw629sjjm9k60xr88pn95weu4wccn0n4jx9nur4dwm5gr8ncel77zj00yduafhz"
  ];
  meta = { city = "Auckland"; region = "NZ-AUK"; country = "NZ"; continent = "Oceania"; postal = "1010"; };
  interface = "ens3";
  ipv4 = "23.152.44.55";
  ipv6 = "2a0f:1cc0:7000:3600::a";
  ipam = {
    interface = "dummy0";
    ipv4 = "23.161.104.137";
    ipv6 = "2602:f590::23:161:104:137";
  };
  ranet.endpoints = let fqdn = "${self.hostName}.${lib.blueprint.provider.domain}"; in [
    { serial_number = "0"; address_family = "ip6"; address = fqdn; port = 13000; }
    { serial_number = "1"; address_family = "ip4"; address = fqdn; port = 13000; }
  ];
  ranet.gravity.prefix = "2a0c:b641:69c:ae50::/60";
}))
