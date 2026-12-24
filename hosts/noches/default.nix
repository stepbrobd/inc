{
  imports = [
    ./hardware.nix
  ];

  # TODO: drop once /var/lib/sops-nix/key.txt exists
  sops.age.keyFile = null;
  sops.age.sshKeyPaths = [ "/etc/ssh/ssh_host_ed25519_key" ];

  networking = {
    # head -c4 /dev/urandom | od -A none -t x4
    hostId = "f8d9d310";
    hostName = "noches"; # https://the-detective-is-already-dead.fandom.com/wiki/Noches
    domain = "sd.ysun.co";
  };
}
