{
  imports = [
    ./hardware.nix

    ./routing.nix
  ];

  networking = {
    # head -c4 /dev/urandom | od -A none -t x4
    hostId = "162ce8c5";
    hostName = "bluebell"; # https://en.wikipedia.org/wiki/Blue_Bell_Hill
    domain = "sd.ysun.co";
  };
}
