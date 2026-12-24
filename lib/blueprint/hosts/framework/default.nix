{ newHost, ... }:

newHost {
  name = "Framework";
  hostName = "framework";
  platform = "x86_64-linux";
  os = "nixos";
  provider = "owned";
  providerName = "Framework";
  type = "laptop";
  tags = [ "graphical" "mango" "noctalia" "ranet3" ];
  age = [
    "age1t62egug36u6mr2my6mm62thj3lcyxxwnjvcc97v69qs74r8uzp6sfeg0pl"
    "age1pq19getzw8ksy9hxenaxzu4z46xevmvzzn6vy7ygx5aepjztccs0g6yn9z6cwwn3pr0x2m6g0r4j0jm3jefe8c44ragggwsk4qrj56vpmskh8cs9vq0qj9lrjwfclm85ewjsps33y8rk2kqxkfhejjffknp34yvwpth5hz0uggz5wqg49czgnmcw3aknfr378pxk0fvcsat4nxns9w2gzwrsrraslqjv8pghwfepqnl0juxv2wymfwfq08z2yqys9h9dfcckyph8l5h46kr0q7u90x6qqtnyt9w0amu66jvpmv7sm7y9ytddxqlks5xap4mrmzmx9wa60xedg9283yqnkl6vkfk5cremdl66uyf6yyq4rvxd9lp4qa8fgd3qyzyfhvslczf2k7swffkxlxgy9ckzm6gh27qvfnmcfm5tfaqk4vwawk2spaqgu45xgxtcmq90w9ldqjxtwjv5d42vyyzgzcf3zynk9rcn4l5n6fnvhuat2e0cvkqdffk54h59shrx7uguwqmz36kx5m4qrvz8tz0st27q88vgrp7yqu2su7vvsqfdgk32ptfxz6cnc6vlqa6rs4yf87ckcxsrgvt5sasgscm5rgzx9r9eqk692q6dpm326p9hd4tz5m48wrqw454dh3qdczvymxuw3rn0npf324tjvd5eywpszmp2sw4fyqqt36rrxjgrgjn8p5h99h6ga5v7fermukvp9juz0ynhxp2w5tvjckxtrnzytdt9akdvakupx6a2wkd5g26zjyrzf6kq39r248ju4vz29rzf0pn0kj2rgyfwvqmmevl3j9uqyfkpnq8hqd57zdg65cmfv7runhesh30xl396kt435cq8yqkaahkggty3pa970xz8jnrj0vnc50zjqewxkcvu9aa5yrz0dtc38q544xvpgmmnnqmley4y0my5q6fcppgpnh4svq674g04qrzypgnnt59tv25zdqzccc4uuts3jxprep04y9ec74e0z42sdyg3rggxylqjvja2p73mgn2dfy236krj5qg89um5wflj9ac4jxycdmjh0q2g8g8qa03y2ptln6eylt907yuv7rf4xdzc9quaxjzf67jnxgtndarnznersfgh84tlgnhrd7ytqtfcgsn4vfljdnh4wvfqwen0y8nzvtrkqs8xawqcrmjjtsn2qs2549ceux93xctyznktu7qfqw5yp2745x2mc2njyqx3279jcy5uze652pzc82fm6d2zj9dwzny6zg5ej28pzkqxyanzzfyyy87ejdp05n6wvq9l3yrq36mh93rxc58yau05gqtdenusuv7vcvxxpz332jnc22h7s4q02tfg4fu4ygmvcmp03anwx42zc28rxvwgnrwm3vnnfj9443qk9rdtvkhu6xn9gceydwq8funkvezq5l58yymcaa2pky60vjk3cha3z7xycz3s7gdfgtmjc343pxuypky0djy9qmegkx96c7s4mp4jx68660w8aah68mujw4mqysyjv47y4jurcwgj0npgjjc3p7jrql764wssr96362rq3rqvs35k7ph3wpnz7e5cqtkc2q9x99nvujuef373a2twtmmlh85hw9zq9y3rpqr0sc37dez2hxuegxz0js6kj3h86xwpnwz9t7mqm2v0jp4zvl30dfmte2jxjlj840e9nfd9rqr85ea0xg228nc0ggtprhnkxa9yagqtcqzel56h5w7d2pswq046wax9xupqhyuh8g35706uek2vf78dsdszuzqz6kzdz96jpk7cqwsqwvkup7f3afxhf87u7sc7ezhalc8wdwvehj5jgjsx9sfve98cpa0g0yw9424dn7an9zfac0acspga532dw8swepy5fgy546fxu3ymp8e4kg57jqn2nhchcvwy0lw0zan4flkvgta7xfr6z3jq5edxgsd"
  ];
  meta = { city = "Grenoble"; region = "FR-ARA"; country = "FR"; continent = "Europe"; postal = "38000"; };
  interface = "wlp170s0";
  ipam = {
    ipv4 = "23.161.104.117";
    ipv6 = "2602:f590::23:161:104:117";
  };
  ranet.endpoints = [
    { serial_number = "0"; address_family = "ip6"; port = 13001; }
    { serial_number = "1"; address_family = "ip4"; port = 13001; }
  ];
  ranet.gravity.prefix = "2a0c:b641:69c:8c0::/60";
}
