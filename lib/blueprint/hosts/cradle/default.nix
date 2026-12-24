{ newHost, lib, ... }:

newHost (lib.fix (self: {
  name = "Cradle";
  hostName = "cradle";
  platform = "x86_64-linux";
  os = "nixos";
  provider = "netactuate";
  providerName = "NetActuate";
  type = "server";
  tags = [ "router" "ranet3" "prometheus" "loki" "csp" "ci" ];
  age = [
    "age13ezermywyfeu7c04nka0jm4vj6gqnhg7cqh0lg75k9r0zuqfhajse7zndt"
    "age1pq122u26f5kgd2qzdxxf0rauuvvx6qrpvjkrqu30rfhanqh4hx2m849tnkrrmh6j6xgss3hkku0ynekjrwhzerggx0lf3p7akv9jw52mvc4h9u6423nk9qcq2vhkfdv4hgzntzqkpm4uqh23e6qx5vz4495ykr2sqeen377f9xdvwkgs5t8hq9xcjdmlwulk8r45p26wnt5qtqmssa70znelu4g8qq32lcv2ftvspc4795u2cqxmppqkmkyz6zenrkrcx00av6g0yw8mmuxc7490gapzcp3sf3udssrfld92r8zdpghf898d3sheck9svwuhsrm2sqehwdktdqzudcrgvcuw7wmxam3z2w9rvvw55fma8lsz8795xjmqzhn3a2shgq3k3p99p89v6cmmgxmmpy6vy3rzuk3vna7wjhx59s3zydntqft3rkz49qa98g59sanwr9skq7frt08rtd8xwgxyg3x79rzen7xu0wp9dms3snm2c5qf3kwxzd8778397xuq0rmltxmp52aequzdzayvmhdnrw882r4pqr726gxrdt847lec4nxn9ele9cgwhfynxt99qstj0hcw3ynp3ce9qureeeuq99tynl4vun3zqzx89tkeymmvx70wyhv8pj6r73xjacjcg568h9rcxdzfptrhcw8qmzultq99yrnkxt96zk6qpr3uvsx0yr3jqj0sr7r27ymvh9t04nejw2n4nufvvd3kygcw7zwpnk23sp69qhfy0eruwlq6urj8hvzhe9ntpsrffvnvkw5yvuulku3ln7vxrkr9ywy567skg279lrj4ccn836ezulafszn0scmu04x554qflstxme43zr326nqlpe2lptxy6952z93yfnhk65km6vp6ukuhemqjhsgw4ckpantt6xqnmxeyzgmcr7fvev9djtavlp88cjmeum4jw2ghprvrjy6dcqk9ma585qu8sv5jpl37tp6234rnh5kpc4r0wp9yf58uq5f9qpmdlqr8dgzglhcqxn0rjalqsgtq8lt20d3qdphxvrxamz0sae3396k92wlspqrsytvppz5j8pu9fcchstuz43aqsnhynzd032jkqgs02nrqepwt08dz9plt2d4h4w5fse8ngm5xc4kxxv4wpm8m3tnymv24x4f5gu247kderecaep5wr5jwkh5c76hqnqssfjejayc4skmd3zm0vf0takf3pn2fd2cg7atj2227gt62ageqr28gkemgp8upp9nvdhcm55q89vs9aje9vush33gy0yyxksf4sxyul5v9gld9xe0uzvz8gt6kcfvg8p6z24agrw8zdzeh9qyykzqdmepzqmezct4zzk7xwec3vtn3rcechrw8s64qcy0nsda97y3ydyhr64uyt7x2zff8fk8h0j508rv8vrf8d0zq4syhxepyymmmsyvkp67qwe4zykh0tru9kfj62yqqn48h3wrsxdvce70utpeeqhhkap2wk6q3qxy75y2dj3k449mtex3pyzjk53y9ervj6pfaerp5u0kysjrgj7wgu35c7xf2tvyhsr392ctwfp0hjvftwz428ffesy855tuufu0a6rs8p43vdkexkytxf9289tkrav8wvvkx9dezlz8e2pf0q5puv79ulyryjler3cxk0y8c4p4vcfsarjj775crl83qgffxsajqvj2ve5qzecvtucwrt0xjsdwwe26ljyejvqc9yl6575dxka4tezlveg4aa4xsquxgqwp7qglj5ntmj48u7cyzklsj2uud24t44c404c4eqhthkck55e6mygza6d0jpmhrzw55mpk2ql4xjl763aa0azlgywl4yl9lkhc3lygpss33paempv7u3cdudvug4fh8rkn6al9aj87qkzrs2y3jprs43g2ggph5d684y7azf60u6kfe88gd5eqhlus"
  ];
  meta = { city = "Sydney"; region = "AU-NSW"; country = "AU"; continent = "Oceania"; postal = "2000"; };
  interface = "ens3";
  ipv4 = "43.245.48.187";
  ipv6 = "2403:2500:9000:1::dc6";
  ipam = {
    interface = "dummy0";
    ipv4 = "23.161.104.140";
    ipv6 = "2602:f590::23:161:104:140";
  };
  ranet.endpoints = let fqdn = "${self.hostName}.${lib.blueprint.provider.domain}"; in [
    { serial_number = "0"; address_family = "ip6"; address = fqdn; port = 13000; }
    { serial_number = "1"; address_family = "ip4"; address = fqdn; port = 13000; }
  ];
  ranet.gravity.prefix = "2a0c:b641:69c:b620::/60";
}))
