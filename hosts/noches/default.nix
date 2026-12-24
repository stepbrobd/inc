{
  imports = [
    ./hardware.nix
  ];

  # TODO: drop once /var/lib/sops-nix/key.txt exists
  sops.age.keyFile = null;

  networking = {
    # head -c4 /dev/urandom | od -A none -t x4
    hostId = "f8d9d310";
    hostName = "noches"; # https://the-detective-is-already-dead.fandom.com/wiki/Noches
    domain = "sd.ysun.co";
  };
}
