{ newHost, lib, ... }:

newHost (lib.fix (self: {
  name = "Lagern";
  hostName = "lagern";
  platform = "x86_64-linux";
  os = "nixos";
  provider = "aws";
  providerName = "AWS";
  type = "server";
  tags = [ "routee" "ranet3" "prometheus" "loki" "ci" ];
  age = [
    "age17q42dw293nnu5pdkargd09f090zlss9ee5wp78vwh54mez729yzqp9kfk6"
    "age1pq18t7yl4ssxk9h4ympf9w9fx52fh788zs6xt2rprr7svd9lc9kjns23hghcawyw605kzk3u5nkz2j86cshzh2fklrkj5pgjcf8ntt3nqjsrt3hkuxtwjzl9scxpdcgkuv85ee6zl04garm6yuasp29nhmnrwafg47wxgqka9qgjkcqpxr9g8gykxygu88yg6ad6m52v4wfs7a4scqwulqwr2fxlljkafavn2lg32ea2tx7jqaa2amcnfv5xjadvrr0sww5ewrfcvc6rl0u9l9hftv767lf745c5gn40ytrnf64kwdq29jd56y5mnv5yyj4rnmrhpzwnpy3cd4zphv23wyq3wtj5yqpzpru0c44qutyyum42k6f9zyljh8rp23ur8ucsqtq8r3wefumw5skrkphdpde0lp92ucnwk8whryyj2p5xh4ze2xqnn9ewnnjxv0nldwt0z5verht3e0jfx3gcyq8233g2vpv23eevr7mypf0uskapa4pv0fy6f7ufmggyzcp5fngxeu6gjkts3t5tuy9xuvel8r3uy3urxuuqd2e2zkc9ytvpdp6jfdvqnduqllkh9d9cjcwzglgx6mhrud5avuxtdfsgee0gfp5nrz4getxj2hs8xjfk2y3y7u7fdzx6tmh74ctktc0xhzung5fmj5k9xg99mnz0q8dsr33ufd9k9pg009swgstdyventkujja23rz5c7culsr23a5xzaqtxepmjxaen6mpszyss3k6pf5k2mpydfydguv9vnymxaw6zmxx99zwk6funfexs7j5ceg7rpdrqsa9u0q72xfgrl53ygjs3dfxywcf9xcuafgpzql4jvvnny0hc5qsr9dakcqvtzdscm6dj7q0myj4p29g7ggtx0zjydht57n2msasyxswdvmul2mtvtyvwp3jk5r644d4yx498d8gcsgjqszwx9cmnw7zp4qqdwhkceqtsl6f7a2pa4245lcyl7u9pdr758d97hpt8u4fx3wgklxtymcljx4zvur0e0qzmanscss88ltn83ccfdewc76rg6nyvzlqx3s3rthvcdas2gegxswyy29jjgmrngxl5un7jy7tn4up24szvvzfceg6s5smde2ergq5kery9cngkwf29wj5qp6r7dzcnl79hclgezxl03hypem0jnxzcvvzv78z4sa2ju0uzdwdknpr66v6ncvsf59negg6h9r9mjaqkxh2c4s0cgam73g85and7fuftcnr229r4gusydlu3vvm3tkfnw3u5qxqvy06gg2czxgunuge8nrgn9yhn9lky5zk4q5anhgmv5c2rwwdhghkqekwg45kcar2mng3qa49g57vafdmrcrc223kfc7fzx20f28czjexgsjzs05neyhhhljc80qpvptmqfxpwz72ula6n8tysn6lxzpsz5gl5ta8kat6xls9xgpkcgmy7fn3zu42rxwhwye78vkefwyppe446d2msel937mw2r2f53lwx0zalye4tr23cswrk5d92vc0pj7y9p945qxpfxtwd20wc6leq44ccy4mmvgn5gglnt0ac5h6w35eadnr7hg2qdsyjva65aruaj7xt5x9d225dulazky6j53g8dzlq8n8pap4cznn92596u48v9d4xzgu2acusv0w4jr8ej0dx23s5q3cjjujvsy290fr3xgjr6n9mhzrv4ptznn5xn9xnjegc3jlrkwgnu9vf6x8e3mp9rx0w3awsvv354fqfa0gqftsv9fjfj454e726vcepuv8cs4gj3ghjevculmm5pa4rrm5k4ndgpauev529dmxrlegxdvrhzfm92j5j92hnksqdup4vgmu76m292w2356dhp8dxtwzn3qr7xd36sfvsjux58d7maalcst555dvcha5euazwj3pc38csmv99qujp55g4yfc0cxzscf2"
  ];
  meta = { city = "Zurich"; region = "CH-ZH"; country = "CH"; continent = "Europe"; postal = "8001"; };
  interface = "ens5";
  ipv4 = "16.62.113.214";
  ipv6 = "2a05:d019:b00:b6f0:6981:b7c5:ff97:9eea";
  ipam = {
    interface = "dummy0";
    ipv4 = "23.161.104.135";
    ipv6 = "2602:f590::23:161:104:135";
  };
  ranet.endpoints = let fqdn = "${self.hostName}.${lib.blueprint.provider.domain}"; in [
    { serial_number = "0"; address_family = "ip6"; address = fqdn; port = 13000; }
    { serial_number = "1"; address_family = "ip4"; address = fqdn; port = 13000; }
  ];
  ranet.gravity.prefix = "2a0c:b641:69c:7ce0::/60";
}))
