{
  imports = [
    ./hardware.nix

    ./routing.nix
  ];

  networking = {
    # head -c4 /dev/urandom | od -A none -t x4
    hostId = "ada53869";
    hostName = "rangitoto"; # https://en.wikipedia.org/wiki/Rangitoto_Island
    domain = "sd.ysun.co";
  };
}
