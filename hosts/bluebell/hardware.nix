{ lib, modulesPath, ... }:

let
  host = lib.blueprint.hosts.bluebell;

  gateway = {
    ipv4 = "82.38.117.193";
    ipv6 = "2a13:a5c3:4240::1";
  };
in
{
  imports = [
    ./disko.nix
    "${modulesPath}/profiles/qemu-guest.nix"
  ];
  services.qemuGuest.enable = true;

  hardware.facter.reportPath = ./facter.json;
  hardware.facter.detected.graphics.enable = false;

  boot.loader.grub = {
    efiSupport = true;
    efiInstallAsRemovable = true;
    device = "nodev";
  };

  networking = {
    defaultGateway = { address = gateway.ipv4; interface = host.interface; };
    defaultGateway6 = { address = gateway.ipv6; interface = host.interface; };
    usePredictableInterfaceNames = lib.mkForce true;
    interfaces.${host.interface} = {
      ipv4.addresses = [{ address = host.ipv4; prefixLength = 32; }];
      ipv6.addresses = [{ address = host.ipv6; prefixLength = 56; }];
      # gateways are outside assigned prefixes
      ipv4.routes = [{ address = gateway.ipv4; prefixLength = 32; }];
      ipv6.routes = [{ address = gateway.ipv6; prefixLength = 128; }];
    };
  };

  # uplink and kent ix port
  services.udev.extraRules = ''
    ATTR{address}=="00:97:41:5b:78:78", NAME="ens3"
    ATTR{address}=="00:7f:df:95:7b:1b", NAME="ens4"
  '';

  system.stateVersion = "26.11";
}
