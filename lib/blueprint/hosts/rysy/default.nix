{ newHost, lib, ... }:

newHost (lib.fix (self: {
  name = "Rysy";
  hostName = "rysy";
  platform = "x86_64-linux";
  os = "nixos";
  provider = "netactuate";
  providerName = "NetActuate";
  type = "server";
  tags = [ "router" "grafana" "backup" "ranet3" "prometheus" "loki" "csp" "ci" ];
  age = [
    "age1224uy4x89k8qg5ml3wvfx9w707necz44g7kk83aytjgvenzwmphqd9ynsj"
    "age1pq1vg2z0wks5gsc8n9enqvu3n9cdjgyjnaekerg9xgelskpjqu64as3fyt43z55ckfgg2zktcg38r9v0gt9ddd72wvy2ufwyu4g5jzf54mv00k3vwe8qkqjmspzssgxwy8psl27w4g66zt8ef3sw2ffg9jgy9dgypsdke42mzaznnrve76p85n2x9mtmqfdl4s7584sckak8206w9mcn2h3j7uc0dur74zqq4zk4x4r7r8rj2s42e582kzxyal5tf2x6y69pu603vk2kxwnxdexs3rgpnr3u8q5ye39rcjxfc478px35vuj96vk8kfxtu7fknpnk0nek4x4kgu72w28gu3hc2le9vnas58z4peaswzfavypsc5r8qvycgsq4s3499mkedc22uthvwh54sjdwgskzqncxpj6k7apjdhdm96shzuq5gps4g8ghh6ts8gtc379l9gpncrnjdyqfnf0s6t5y3ne79n6xumhgxje905y3qkdqlzr25zva2m2np8pr0px5ww6yjlyjptvqdvepkc3jy952uqja2u2ns6sdhqx02ntthwcy0xzs3y0fmqfy9vcgx0rn06zj2l36dp242m9j64hcswt0ncxprvn69f7x4fqv3jz2ff9ylk0x6eeukc256wwdp4nd9qqzq2748dcq3mu0arjvh6pfnyj2rekt04ms9kthuuvutc5ns9qefpzvudr277e4xr3vrenmylzn093p3xkq32texp3kcs6uyxuf2z6jge64xw9n75ph5nfyj35tmugga5gvelmjzs7mg7xda3fknn3xrrfx9r4v9qmqg3r40kscq3vcyy66xe3ryu82waktej5ygrdpx5y2zhepdd6n5s888dtsgek8jxczw52npkxutgth0pu8s7dx5ex99ytzsawjg5ecue39dxmcens7rq2fp4ztfsnc75rvw725qf9yajpr8zuxpyzhce24lqxfgu5u4xhk5j58xsxcltp5zagkh6jrs2ds6xg3h9mhq3z39mgq4a0kztnc5n544929jlppkanc07u0zpezf67pzzmqs9sdrr8xak6zge8ss57mpagsss3elqtdvf8c2pgm4c6a4yxg2zjxulhy3he32ddjays9fu93z6c5vkrpvuqzjkj3hrq8g6elg6yf7ehe2l3c2zgkp4e0qcytngjzv3zd9kjrff4ct92yh3p4qnccvksvhhy5yck9afm9pfkt7mvtc6rkd0w3jpy3h93cxqg0puvwuqyjdce7sx2jgmtfqpfspnfcvh2rt4jrxctlpurqrkywk7ftq5yzuf7jvpgy4d4c9upfzc22cf8gqsj9y4g74gvt2eha20n0zhuxufq7crqky54awec4cucqlh0wq0kwqmlae66n9utrl2ns9x2erwfyp6zzq33t39epxnc3npep0xxvwrzuws2ar5ppwtx8ky7qu5363kmdmrn6djk58l8k59qg4jmqxlan0qcff6ryk8xthu09wd38swl92v8aa2puxhedmanycvrdjmpwuqyetdpgcwngfvfnr4qqjrzgskz2rtjmweeklgug658xk78l5v6csuyd40e9u9qz67vkxgt93uepvtz0dkzen88rdqksk4pvjwd2w32yda9jx8c8gh2wcvmldr46weu4zy23q6wzam7uqpay93qxlwzcetcjyfm0txr3fsjr0xdvx2cwqn8t7qg8zehsf96dsq8j359hdwf097fvtxcsjfcnxrk0xqvwlnfk2t4x57y7yuxyvt9zduzt0a5fc8ega7d2wu03vmjpheej0guyc9wdxvhz5njukuvskduup3q98s233nrq6szz0g5ff22lh2hkdt8tkyu3nav8ex60u4nuwlz5p882dgt8lkvhkhgcl9nu3xv5cnrd5cl92qlvlc2y2gqscrp4s97r7hdk0v0wz082sxek3fe"
  ];
  meta = { city = "Warsaw"; region = "PL-14"; country = "PL"; continent = "Europe"; postal = "00-001"; };
  interface = "ens3";
  ipv4 = "45.159.98.222";
  ipv6 = "2a00:dd80:40:100::6f";
  ipam = {
    interface = "dummy0";
    ipv4 = "23.161.104.143";
    ipv6 = "2602:f590::23:161:104:143";
  };
  ranet.endpoints = let fqdn = "${self.hostName}.${lib.blueprint.provider.domain}"; in [
    { serial_number = "0"; address_family = "ip6"; address = fqdn; port = 13000; }
    { serial_number = "1"; address_family = "ip4"; address = fqdn; port = 13000; }
  ];
  ranet.gravity.prefix = "2a0c:b641:69c:fc30::/60";
}))
