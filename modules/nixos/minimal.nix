{ inputs, lib, ... }:

{ config, pkgs, ... }:

{
  # nixos facter turns on dhcp for every detected nic
  # for hosts with networkmanager enabled networkd will start another dhcp client on the links nm already manages
  hardware.facter.detected.dhcp.enable = lib.mkIf config.networking.networkmanager.enable (lib.mkDefault false);

  # lower  than option default (1500)
  # higher than        default (1000)
  # need to do this since nixos for raspberry pi module set mkDefault
  # for the kernel with rpi firmware, and we'd want to keep that but override
  # the default for other linux machines, which is set by mkOptionDefault
  boot.kernelPackages = lib.mkOverride 1250 pkgs.linuxPackages_latest;

  imports = with inputs.self.nixosModules; [
    backup
    blocklist
    fail2ban
    nftables
    ranet3
    tailscale
    time
    inputs.ranet3.nixosModules.ranet3
  ];

  # turn off for now
  # it dynamically reverted boot time sysctls
  # e.g. change tcp_max_syn_backlog to the kernel default 138,
  # or overflowing syn queue under ci push bursts and timing out tls handshakes
  services.bpftune.enable = false;

  # services.prometheus.enable = true;

  boot.tmp.cleanOnBoot = true;

  users.mutableUsers = false;

  systemd.services.nextdns.serviceConfig = lib.mkIf config.services.nextdns.enable {
    CapabilityBoundingSet = "CAP_NET_BIND_SERVICE";
    NoNewPrivileges = true;
    PrivateDevices = true;
    ProtectHome = true;
    ProtectSystem = "full";
  };

  environment.etc."ssh/ca.pub".text = lib.blueprint.ssh.ca;
  services.openssh = {
    enable = true;
    hostKeys = lib.mkForce [
      { type = "ed25519"; path = "/etc/ssh/ssh_host_ed25519_key"; }
      { type = "mldsa44-ed25519"; path = "/etc/ssh/ssh_host_mldsa44_ed25519_key"; }
    ];
    extraConfig = ''
      HostCertificate /etc/ssh/ssh_host_ed25519_key-cert.pub
      HostCertificate /etc/ssh/ssh_host_mldsa44_ed25519_key-cert.pub
      TrustedUserCAKeys /etc/ssh/ca.pub
    '';
    settings = {
      PermitRootLogin = lib.mkForce "no";
      PasswordAuthentication = lib.mkForce false;
      LoginGraceTime = 30;
      MaxAuthTries = 5;
      MaxStartups = "10:30:60";
      PerSourceMaxStartups = 1;
      AllowAgentForwarding = false;
      ClientAliveInterval = 60;
      ClientAliveCountMax = 5;
      KexAlgorithms = lib.mkForce [
        "mlkem768x25519-sha256"
        "sntrup761x25519-sha512"
        "sntrup761x25519-sha512@openssh.com"
      ];
      Ciphers = lib.mkForce [
        "chacha20-poly1305@openssh.com"
        "aes256-gcm@openssh.com" # servercat has no chacha20
      ];
      Macs = lib.mkForce [
        "hmac-sha2-512-etm@openssh.com"
        "hmac-sha2-256-etm@openssh.com"
      ];
    };
  };

  boot.kernelPatches = lib.singleton {
    name = "kconfig-optimizations";
    patch = null;
    structuredExtraConfig = lib.genAttrs [
      # https://github.com/iovisor/bcc/blob/master/docs/kernel_config.md
      "BPF"
      "BPF_JIT"
      "BPF_JIT_ALWAYS_ON"
      # https://docs.kernel.org/admin-guide/mm/multigen_lru.html
      "LRU_GEN"
      "LRU_GEN_ENABLED"
    ]
      (_: lib.mkForce lib.kernel.yes);
  };

  # network optimizations
  boot.kernelModules = [ "tcp_bbr" ];
  boot.kernel.sysctl = {
    # bbr congestion control with fq qdisc for pacing
    "net.core.default_qdisc" = "fq";
    "net.ipv4.tcp_congestion_control" = "bbr";
    # tcp fast open for both client and server
    "net.ipv4.tcp_fastopen" = 3;
    # path mtu discovery (important for vps with non-standard mtu)
    "net.ipv4.tcp_mtu_probing" = 1;
    # keep connections performant after idle
    "net.ipv4.tcp_slow_start_after_idle" = 0;
    # reuse time_wait sockets for outbound connections
    "net.ipv4.tcp_tw_reuse" = 1;
    # listen backlog for busy servers (caddy, bird, etc.)
    "net.core.somaxconn" = 4096;
    "net.ipv4.tcp_max_syn_backlog" = 8192;
    # 64M buffer ceiling for high bdp links
    "net.core.rmem_max" = 67108864;
    "net.core.wmem_max" = 67108864;
    # tcp auto-tuning range: min default max
    "net.ipv4.tcp_rmem" = "4096 131072 67108864";
    "net.ipv4.tcp_wmem" = "4096 16384 67108864";
    # udp buffer minimums for wireguard/tailscale
    "net.ipv4.udp_rmem_min" = 8192;
    "net.ipv4.udp_wmem_min" = 8192;
    "net.ipv6.udp_rmem_min" = 8192;
    "net.ipv6.udp_wmem_min" = 8192;
    # nic backlog for handling packet bursts
    "net.core.netdev_max_backlog" = 16384;
  };

  # copy.fail
  boot.blacklistedKernelModules = [
    "af_alg"
    "algif_aead"
    "algif_hash"
    "algif_rng"
    "algif_skcipher"
  ];
}
