{ newHost, lib, ... }:

newHost (lib.fix (self: {
  name = "Kongo";
  hostName = "kongo";
  platform = "x86_64-linux";
  os = "nixos";
  provider = "vultr";
  providerName = "Vultr";
  type = "server";
  tags = [ "router" "ranet3" "prometheus" "loki" "csp" "ci" ];
  age = [
    "age18np64w0h4adalpwxgdysppjy4hqd6adhrrmz7q2xekjyczzfes4qkj52uj"
    "age1pq15gjs2remc90nqrvznflvjmrhdfu834thpckn3v26cghhkeqfsg9ua8h9d72d0s4q6wnutyn67qg48szzs3p9rntyasf0sdr2vffym4pxrkldy52aqtqjl56tder4zass8aeunjkh8galgcucey9fg6f5s09p249hxkv45ue3v9nt6dkp33xrsxhmmxj4h7vmrlstd94pwxrsnvp4n25x669dsn3zjk55pqhkkrh6sc0m7up90luqtc6k392eqctf9dcv57cnqz765rl5xrpy08ajs243n7dda8an8cxyrc6esyrh5etpcj6th8q5l5d53ffmyru3t27jyunlh8sr0yd3n9c4qs9grv9ma3fkzjzruncz5ctmq5u7mym7pxcl0h48q6eq02qwn92eaz29es3ds2yjaf7thp7e2f9mjxye7evq7mtylah4jr389gt7supn7lp8azwpyct6rc05pww40d7jlzj8kjzfspu9j7mew2zhj7l2caj9he3xtyjxep0sd223n2jdlcaypakplygstwdj9p2f5akxk5x9k42rndd697zts9zs7vknkz6zmqykrrxh3vnnz4tqyphjwrqf3zehxr2h9mn6vxsx2lq8jkp5qsg6p98gs520vmpt8wlnvvq6utrky7e3ps640qwmaxz658xx0qunuywx0k832tjts2tgnxcjgeeulq3t0d5gvr9mssgxfc5epq62azzrn4czcrq47pn0sa9l0tz48n5xkn6sg6hvd992kkzmama3m3nyh6c0q4c2zz3f0vu4a92tglttxxphj3thtx57pqxqxczskn0kt444cv8hkjm59ymrwjz2dnqj20k4h8pwcwvmrhru93cjfpyxkt3e30t03j6n2s9qhakpdm55c7ggfj2t0294d7r536yju08psjert00w28xyl7en0qu94zdsezmgck6m3wgaslrts3588363e8y4prfv4zcqfdv3c5zs89qky7y0szfck49vykeu6pfhqdpnrz9apf0wewlqgxyq77fraueygdqupwvrq66wxuzf5z7x4h04cp9jfrhumjv633mt6m2gvrgkyusp8jklfjk6qccduzw8c96hh9cnzclcej0ptrzcwlqnx07zr6c2kjrhmsmtqqnaaryf96c93pange3659vfnmpyxmxzt5kktl0z0w96zqx0wqwtcpfhakckvd00ktaaegkmf7pprtz483j2ngzw0rh8z6sepvrt3f4635etjvgyc8z893zsn5yelk5fuv2r84m0grlw26scs6j6kdty6lhm0glyj77jvaw3c73m90ktjwkeyyrsv96jy2vp6k6vae7xeq45xnqwk54nwupyqdenz7f8hueepp4lgl0pas5u0xnj4lu40x3fzqpcss2euh82w9qtm3vjlvhjkv3jcxmy7ds7xgdgggnjgue53yxdk94f65tuave944re8rw85mtzdxf4k7w9nnyzz7rht93z05hcxrcmua0epx9m5yj542d5wx4vpsz72j5x6kptgt6p76x2quxsrwrxwygys23ywkg4vcq6swkfg3qmuam5t4gsqk4kj0k289zzzw54l30qsqmc6ssjxnvt2fuw40dzcc70hsrtrnytlqfjnzxm5j5n5fdgd43aw2sjy3034xystj7y9gsjm4swsn6ytelfgxtpkw9vhyxg5c70rmjc2a6kyqn0cqkhw5m7qswxh2et694u3jy6p2j3vval2sy944rza49kh0r2smvdh89h5kmyk0vy9gyh04c6clhmqz45grx0dpe6rygm3dkukcurn2dsme7d203pe4h2pgxjrr9pucqy2qt6wz9wdgp0h7ad0c2kp0pefl5579hg08xwp9lve4ucyk8wugdtczpwtrrm6nknl48uwzal672fskv7qvlahsjzp0639e8zkc2gx5478k8e"
  ];
  meta = { city = "Tokyo"; region = "JP-13"; country = "JP"; continent = "Asia"; postal = "100-0001"; };
  interface = "enp1s0";
  ipv4 = "167.179.116.147";
  ipv6 = "2401:c080:1000:514e:5400:7ff:fe0c:b3ad";
  ipam = {
    interface = "dummy0";
    ipv4 = "23.161.104.130";
    ipv6 = "2602:f590::23:161:104:130";
  };
  ranet.endpoints = let fqdn = "${self.hostName}.${lib.blueprint.provider.domain}"; in [
    { serial_number = "0"; address_family = "ip6"; address = fqdn; port = 13000; }
    { serial_number = "1"; address_family = "ip4"; address = fqdn; port = 13000; }
  ];
  ranet.gravity.prefix = "2a0c:b641:69c:6a50::/60";
}))
