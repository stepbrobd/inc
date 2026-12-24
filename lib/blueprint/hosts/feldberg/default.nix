{ newHost, lib, ... }:

newHost (lib.fix (self: {
  name = "Feldberg";
  hostName = "feldberg";
  platform = "x86_64-linux";
  os = "nixos";
  provider = "vultr";
  providerName = "Vultr";
  type = "server";
  tags = [ "router" "jitsi" "ranet3" "prometheus" "loki" "csp" "ci" ];
  age = [
    "age1v84xzrqmq40fdlxjvc0a6w526jmllsfmarql0yhjlqgpdlcpvq8sezuft0"
    "age1pq1ykt9hzcjkszdc8qfjgh433ckj82p3ec5eu4jgkacscjg4u9eargzpm3nkw55vl0dgdcx0xztl4zy2kwcsj6etpw7xse8r3ec98yp3ukn0s4dg639wkczydacxetchvgcrcjzygn8zkjvhuees4m3hfzrvd62erjcxlqjpkqrjnu6fql35ttrwu609w5nlwpxj6vu60wt39teqjk2uy0ezyjzzl24mj39yuaks22xyxt8w6ykcdr97frr80l9r8vauj3fqvd60kqkfpmu3pntcrus5x9fejar852m23feyw0zygu9wgygnk6vap33mg4z37s35sa5tnpkfrx20qmsdu7kfnq49f6kuclncfgzzsuqesnqys5hnf3ltny0sfcxgcmrlwx6v9w248lmv4c4k5f53xaqfayjd50zyrkv9rzyfdwz5u7gxrs5c8s8jcfyxffvvs6ysq7repct5mzxdva37vv3zaqa0akqmx5k4x7kjve6aj56vj4g5224umpjnjftgllvw5m8g763n6d5upuq476c9da8624mfcdxu0ttljzezec44tlmkfw6uvmp26vudpyk9p87s2va8rryqhquyetr6zp6t6kvfr8ag32m5prp80vxv0aky4gx2uv5vkkyp9ccelc52luqgr86dr7rwg83l9rr6nyj9zkn5nkp5tucw6qwljug5xmulqmmyeezcksk0dxch6jrq7v2nvlrd72mw9unyy8kt36ds4s9t7k850ccr8wgqhydz46nrez9rmxkewcgywtzx3pnd4m7fq2nxkq30rzl2zhn27p7tcg94c7r6c744uyh9fe0ag54ys6rklkpwy9s3rfaxwnstw3rgpjddrck2f7e5tmt2a4psyqc7cucva54tu2x40mhdrzjss4vec4lpkaq26lc0smczaz8ujr7q5p6xc5ykfxtdckvjaxfkgjyjsenqaa6saverlxp9jnl3ss5reqh356xrjfeh53dy2s9gahxkzf0jqrqp3fkefuf39dpq64eaqnmltssl5x5k882zq9ehs0m0xx93kvgp6vfdec9vgk4cvus5pg868wzgjztpanzyphtceppx5y2kru2w27t3atjxjqm8p9vueqvgsq2vg8s2ucpksflja8uaf602t5qaukh8u2strn4y3mj0afe85wt6egs3am8dfnp6sfq6yx8thgs0x8tz23lqe8wd386x2q74jdrpcy2gcrnkrtfs432vw5uy794ng32ehhxcgphqcs8dwelm3m458f4ewy73tp72qxaajv0hl65k9hmsf9znp6nlg5nu8xy9dyje38vdl6xg9fcf3y6lvavwtrhp9wmg3xxe8vmy5g09v33gdyhafzpzgn6glcpc28jkzzpgxapv8r4q6jgznmj7xdf7qcrm5e82pgzxk8a2jds696a0zsp0rcuq06h0e309y5s8zz8ag2lwaes8zgt9j069js48ppw7gmrgw24y0lq2v9gjcrgrwwxg6dr4nk8u7n8puyue9jhtzz4wgqtssjt6gfppf63w5kpv5vrwcajffc4szsgp45kf0l064dzqjsjavcz3lruqf9hsmmpzsg8tmqeuf79ttepssc8dz5524c5ccjx99sue9cvka7qgc2tycrz6d45whetk2wewuy4y4j0syl3fzrv6xefgmfynwp0erwuwad5m2grpf5f7mwcpujjc7qsfxsfjz2y4ymmjjzx3sytjm73vun3cgzdqwvrdkxfvlxhynqz7fcu2ws4zyjqzja3j9n0yj36qulw34a8c9wrgwcfe78jhgt559tch73r62jzkaqr4ualys285yycuxpwynxtdxqur327qjq6xzjn8jp96kar8sqwhnkmdve4cnynj24m4ttzgy9g29vx9va79t6a7rz2824ptuklrcpxrv7nvcfgpzs0x5zr9ras"
  ];
  meta = { city = "Frankfurt"; region = "DE-HE"; country = "DE"; continent = "Europe"; postal = "60311"; };
  interface = "enp1s0";
  ipv4 = "80.240.18.75";
  ipv6 = "2a05:f480:1800:343a:5400:7ff:fe0d:aba7";
  ipam = {
    interface = "dummy0";
    ipv4 = "23.161.104.144";
    ipv6 = "2602:f590::23:161:104:144";
  };
  ranet.endpoints = let fqdn = "${self.hostName}.${lib.blueprint.provider.domain}"; in [
    { serial_number = "0"; address_family = "ip6"; address = fqdn; port = 13000; }
    { serial_number = "1"; address_family = "ip4"; address = fqdn; port = 13000; }
  ];
  ranet.gravity.prefix = "2a0c:b641:69c:39e0::/60";
}))
