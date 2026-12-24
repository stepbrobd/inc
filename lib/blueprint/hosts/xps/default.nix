{ newHost, ... }:

newHost {
  name = "XPS";
  hostName = "xps";
  platform = "x86_64-linux";
  os = "nixos";
  provider = "owned";
  providerName = "Dell";
  type = "laptop";
  tags = [ "graphical" "mango" "noctalia" "ranet3" "mcp" ];
  age = [
    "age1g8jzn5enfn892aqqgnk4kknyzte98543v2fc0y8qaw2sp778y3rs574cm0"
    "age1pq1radqfuc8rxpasj8gcdt0f49s6uenn6huelkj42z4v5mgn4e2as2xapfxxhgevg53p25rv5jny7zmfqwge32r2n59yvt097j6e3cfx8d3jvgadwhkz3tprq4f02pcp2463huw226txgte03nx0lktcytmwewtes3lcfvzzckwa8kfq26vz0f80wd8uee28dmf79utztgkqr4222wsq5pdd9jgauqva55nsk5gxp0aldd0qem9ey3n9jvj3z37ft9nex2v5v3ndqz8qrecrwf6q5q7ytr5ade2stznnfkcwdepvzwsh35w8znahqty2e2vy36ptzclx2ekupu7jdgeqzfqf2vpkhslz43vhx5xqw6tr0pjvc8lkuzdswrqhsdcj7jkffv2zg5xdpdxssqlewa72zfqyzutvxnfczndfgj04wc6mqrt9d9zht4t3ymj772wg4u2m9epsa9fddeyh2rpe8rjg3608ztfh3gkfhz6rtlw3stqv6ztvaepxdjqfcg5dxef76emqdx9aasxu9v4e7tpsx4ngg3taxy256u8ewfeslfjsgr0zpk6nv3n0ljcseu54ta4nnkf6ackh77gksvq273zjywlskmk7ssyuv3ev7pr789q5nk6fywj9vva5fdxxydy7t6erp6nx90z6zkc5eww20t6ghx3guu3xf3fcv7f4v5q6qfzw97ryvenkwgs2hywqkpcykc5vpxcxc59p8fmqnyftcnhla4c5chcyhmnj5e4633fy6eamkn4my5kcgtusgfd5ddyayn5zudqc9x8snemenhz4f7q075x6sfzrmgkqm4wyeavdf2y7u96x6gxp3sksu58vdp4vzxsv9gndvwvnrp4zj973q20sesukvjh247geuavtd5f9f4umvryyd6sgnzferws4ah0xpc2g3p9gy9l07t6q5y65we0s5awu6r276sp0r269vls8xyazk0qqgvwwf4d7aztygajgvz500q6gj9sgd2gf83zy7gswwvzrt50gsqym5ymdh3hm4jqcg6gjuprkk3p3ggz0pt3k02kruqrdd33zcepegnyvgv88t2csg2scjgsls3adekgdnvvx9e2wetdh3nrwdn86kwxewep3hq3q5ehhn9d8wvx76vdtmsmkvcu855qx9kfnscxvkgd77aumpt2sd9yqskra2hnlkqxgf3ss6w5n7ynjsl8lxywz2p4c0g2s0srq8ztwdfepymsfsxy5ptzqm9z0qw3h3e7nfx6jx2rwajjqxkkth2vegtedvlkfp5svesr473zcrlf8tewn9fkcfagwdfna0xpx4xz3y3ayxsu82cfmdyse6ff9vm8gj5gu238zmrf0ekykvkvxgqf3w5gxqc5gpmweayzrp2qpzyygwmyj4458y4v03cjlryr3z0kym0msu7qwp30ysjg30eeh6vd2arq6gj799da0fth7029tptsnvqlmy4a8gmrunrxyc0h3h0rnq9wja956dsazzsgw3er2yvsqsp7q30hmpzzfwp4vx6ctl58ex8u3pw66gnr7gjjwm2cruz49dg3qy0vdussr2zmr9jgfm7ngtkruz22szv6a5tzvz76fp079f9dwxfszfeu3226xjjknvsysazd2qvkce67506trgeve8dsfxs8rjvcg6usxgjxm79mduul4prjgxejjh935u7ygcrvgs73fzf8757gyu34egmz355zjsyf5hahjapjecxvas94ru0sjgyt43p759589wk9nu7pxac2xuhlzsan4xn7hya5xygyr0pnvvxtptfck3ge44xvvw6yxln6s992sv7rxz0uj602naxlldgrwx4vpldt4qwc64pjnat3khrunrxaa70z265ps78mrz09kgz97k870a9wgum8fvf3cfzu946245rr9cn3aytctpfx0gmnedaw"
  ];
  meta = { city = "Grenoble"; region = "FR-ARA"; country = "FR"; continent = "Europe"; postal = "38000"; };
  ipam = {
    ipv4 = "23.161.104.118";
    ipv6 = "2602:f590::23:161:104:118";
  };
  ranet.endpoints = [
    { serial_number = "0"; address_family = "ip6"; port = 13002; }
    { serial_number = "1"; address_family = "ip4"; port = 13002; }
  ];
  ranet.gravity.prefix = "2a0c:b641:69c:bb30::/60";
}
