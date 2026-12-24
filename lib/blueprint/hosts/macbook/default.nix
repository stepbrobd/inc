{ newHost, ... }:

newHost {
  name = "MacBook";
  hostName = "macbook";
  platform = "aarch64-darwin";
  os = "darwin";
  provider = "owned";
  providerName = "Apple";
  type = "laptop";
  tags = [ "ranet3" ];
  age = [
    "age1hap7a5dph844sud5j4sg9t4d9g04sranzuu7ecdwtjfdr0ds9dvs5zk6l4"
    "age1pq1nzuktrsq47tdqq6r7zfy57j4v9zzazmzqw8ard8m56cem4ftcz7v00mvpvdgqyjcwsuky7eunxmqaz8rjgmcfns5s9h6eq4vet6f2eg39gfyy77u3xspukq290m34qkj064dkymq9w350fr7rrz83m6pyp782apqq2et4szdjhpjt28s0udz9z4alzphagg05va5fx04y8qtwjc2zzym8w6tk3zfnulsdnsgvzj2wskgxqy9y6upzn2vr3un22rpayms36vsuwu3l4z90zqcqkjh097n465ppspyycvfcpa2tq8pxn85acs29tcv29pyfgdtkv3fvym0rsfxn6zr85w20c2z9yvf3q5ajdjmn8duxpwhh3z39tpvu2zsr4yll4jplyle4cln54hnwgt5ruuf5vamtpq8wcp4ffmf99mf86mfyx6m7hcgqh28rgh2a2s5xedrvcdf8249qxe7tnp729ataj9d0u52ckpfgaryx2pfch9sn7e3wkqg77l6rkqzj3uzujsu9udmzf64up288r0kznjuyjyjss5yjz2rpa3pcn4wt9pgm8yryxu8prurz2esz7s7swz2s93c49zq47r5q7554m0nzzkx6hr0azd6nxkrjhvmhrt74x787wmy4kwghyg5vsh3q36nqrrzuevuwem4r9esrq5zwueywq6ukyfdrg35jyz2f44yg2ct4jw3axsuv44s4aehektq47fln3r4kcqufq6g7gvcljlkzvnvz06fady3rydnw3gfj49j8x75vvnrusc0a649fany6w9yn50zzj8fk93jeynemr6zfcw638e2pxv8cqul4f5hf8te53nq90ah2km6w9xepzy7pej2vertelu4pwkv69sc5cnuxn5q9np3527lccd3q7t2elqe37qmkdvx2fr3ksywgdhfc5krn8jvqcqcqe0npd6sawl4x5c3th4hf86xqkw9q7933jde6udjcdeunzer3tpu4ftln937r25xh77vwgwr3y3msd3v3x08ap6cfx46ustkzetdpzckvkhmwqc5v6gkusfkvaq49rssc49a2ys968sh3u4g4kgsy60q2guy9dtluwnf8nan5suvfqhh693vzjw28gf8wrtzwn0stduh7sn7juf0rldg43gcq84my2qu6fd4jym7ljmjszjyklx0wm5pcqmqhdv60grv22hv85qqpgxqynqwucm8qyfc2xjnwmn50s2ll3w7usvesz2jxnerwdf2qh44zfz3dgv3l0kz2tsvgrk8nxk3fjntfrq5hkqm3txzcdchwdq2v7slgs4r6qj9w2smv0awv95923cchqek6dc6wj93p2c78vlj22vl4mpxhxvvthys4z2s32s47gcv5xg6l0ct8drx8vt4c66xfsaggj2r8e932t2ynefc9j8xkkf5ahr4jv6f478hwguepndznsusq9zqa4xzz5vg2ruah0z0ag27w77wlr95f9kmgm5frxjt93234jarcge6e57enf7ly76qzdwrk5a4ua96sv3xggxnfgyx23lnsudfxr3fe2cnpk2q8qnngaw5fx9gwwwzlyvknrk0tjvszety64dgfss2l3h930kgg4d3rw2qn32hn7zth02xec8jewsqtq72swk83k6u86mzvvy4nyvu8yzkejr5mlu2s355vrttcac85ga4jfq9ctz643jf8ews3xlpvsx8uuc4kfzn4xvxkc7gykr9hxwxcf45jy4jqt9g55x4fv6q3dypzam5634tkc3hyp33rg5q2dyh9y5j32at2ddzdupmd36kwvwss5q7sz5v3gysc3274t80f0qgzcdn585gzd32lfdmcrdxe2yer7yxkvnhymaccdtyu283evrl6mzeesfudg7eujsqq5l535e9y2jq059lryl47wf7lnlwmwkfdcljfg9gd4sf"
  ];
  meta = { city = "Grenoble"; region = "FR-ARA"; country = "FR"; continent = "Europe"; postal = "38000"; };
  ipam = {
    ipv4 = "23.161.104.119";
    ipv6 = "2602:f590::23:161:104:119";
  };
  ranet.endpoints = [
    { serial_number = "0"; address_family = "ip6"; port = 13003; }
    { serial_number = "1"; address_family = "ip4"; port = 13003; }
  ];
  ranet.gravity.prefix = "2a0c:b641:69c:bde0::/60";
}
