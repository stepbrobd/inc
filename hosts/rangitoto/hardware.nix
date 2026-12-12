{ lib, modulesPath, ... }:

let
  host = lib.blueprint.hosts.rangitoto;

  gateway = {
    ipv4 = "23.152.44.1";
    ipv6 = "2a0f:1cc0:7000::1";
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

  services.udev.extraRules = ''
    ATTR{address}=="00:4a:36:d3:87:56", NAME="ens3"
  '';

  system.stateVersion = "26.11";
}
