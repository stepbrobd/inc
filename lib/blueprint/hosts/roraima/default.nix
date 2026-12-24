{ newHost, lib, ... }:

newHost (lib.fix (self: {
  name = "Roraima";
  hostName = "roraima";
  platform = "x86_64-linux";
  os = "nixos";
  provider = "netactuate";
  providerName = "NetActuate";
  type = "server";
  tags = [ "router" "ranet3" "prometheus" "loki" "csp" "ci" ];
  age = [
    "age1a6ecdm7kqslt2xg52q6grdy8emqrlxz4mzgd707w5k238k9p8stsn5tttp"
    "age1pq1k4jyjrdk2yc3vcgaagj727ufqszm3pueqp625t35stptfcjuxwzc6enjqrxmhryetd5c5090vp6kl3fveyr4qg2cz20hjye3sqfgj869keesy9pwxd8ppwr9a8mmtlkvzzjc0vcdu36e3nqajufm0wfr2dnszt0euz609kykntmcyzvq8425jagyrzkqzutfdh2fu2yu9aslqlj4qngwff6smdp8r88snksgfnezq2wyl2gje0u2j0048y7u3x9yeym60d2p6amsfrvqyn8ldz2w88xlfknh9y5cqvpnv7f0pr8pyapee5p67rp64dpjddlfrj0ty55taqqf045qydypd8a4qkex5q9yzsnzgyy4772p9t8uqfzfgx0rw62fg24tx3t63w5wyy2xx2f3z4jpp7vzhdf3h864n2m9kkuek6mzelv694eg8uxp08rm6dcyycjqy09rv9lhk92p0r3gj2sx2dz8psp8aqqn4zll4fznx6p5rajeqnj9rc5gn75ej8wf6atmy4f8desyyg86yvsgyktxs5jgt6vwru9prs9kd3ycndgxs5s469q7qfr2gv4h2f339vlvs4u5dect5yyq6lxgxtvxqvravvvfqp2l07qzncpkq8q0h056clpt4r9r9mvsg5c95fepca7y6g6597qffrdsjyv9rsfepp4uc4as8qt3df954tzz4qx032ur4q67exqu40kqsekn37gwvwcpdvjp6lr4rzckzp2gf3kgyxeuszcz45am46jeaz0xv4whj48ctgm0ng64gh38vwt2gum58txfv3exzw9crmqunkexqtgfzc0vc40x4sv3k2z6tewe3txk5a6evcu5des8zss2vky60smcqfzdsyv6ms9g5ydzfknxvp5tvda4lwj87keuvn5z0llj3sqmfz3jk6fee9kzqtnt9ex9tja6glugtx9pu2m0grxgqgayhzza5pt8537t4uvvtjgt9ll559maqxzecaft2szas07xltp62kctfgal9pnch4uj2yd6hld22j5lxkh5v33w4cwqsl2jlva9v5uuc00avewhqpsp6hfesppkntmmj0reh33z07d03fu6xngvpwlpxtkw7kxpfarj6xxzw8vxc6y2wjtmqz7mascj56fkgv33wvfuv94cfg5wfknm8zyhqykhdtc7glz9cv3sxgqlkluz5krgcwrz22u24p3qwuct3q96ckt3es74z3uhxcwmyxgjv84tfajstqqexyv9dfse57k2uczcr9429kjk4qzt3zav7awzjvjxjex4napvjxm7hwd9td3u7k6vwjdv0uh04dpk9w7la3nlh4s5ezlu2xeswmzmfs0q5y5fzdmry4dh8wjhepgrzk2fufq3ehwfrh8e5p0524ysu6xv6adckaz9zf7nfqmjs99ecf4ck3rs48zswgaez99dq4yyrjv4a4nmzqmvryp9de6822dm7whtfw7dstg2774jga4y8s2su2wyx7r3qfdq7jk2vljuj4z0w75zdzm504cpl6acsd5lsmsl59r7k35yv0yfcxgvjmdu49vwcuwrldjm6ed56d9fw848ejs4dfka3aqznh54lsjyyejnz3u42vlaazd9gajk53hyhyfmvuvpzczy8xy5w8yjj3gj02ev2u574gn0495868fe89l6e52692d738xtc6usklg2rvdqvdlkf0ha5qjph9x9zs22cperh9umxr9vnpcs6hq4j8j3h08y2ws0c2r69q3cgfnr4nj47cterxhpz8nzvgu2a62n2kmuc0qhz7k7chtl7kkmcufur4tedfkxr0ge5kklzvxpf3ktft30lftc7kx8gjnmsyd6wxvw9lc4cyxmrxps4hvzayk626x0yalmjxfzcckwucu8x6hlqf0kj08xch7ee27uvn8cn3ans7u0pgg2ypyd"
  ];
  meta = { city = "Sao Paulo"; region = "BR-SP"; country = "BR"; continent = "South America"; postal = "01311-000"; };
  interface = "ens3";
  ipv4 = "148.163.220.57";
  ipv6 = "2607:f740:1::7f";
  ipam = {
    interface = "dummy0";
    ipv4 = "23.161.104.142";
    ipv6 = "2602:f590::23:161:104:142";
  };
  ranet.endpoints = let fqdn = "${self.hostName}.${lib.blueprint.provider.domain}"; in [
    { serial_number = "0"; address_family = "ip6"; address = fqdn; port = 13000; }
    { serial_number = "1"; address_family = "ip4"; address = fqdn; port = 13000; }
  ];
  ranet.gravity.prefix = "2a0c:b641:69c:e880::/60";
}))
