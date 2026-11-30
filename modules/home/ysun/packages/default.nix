{ lib, ... }:

{ pkgs
, osConfig ? { networking.hostName = ""; }
, ...
}:

let
  hasTag = lib.hasTag osConfig.networking.hostName;
  isGraphical = hasTag "graphical";
  isDarwin = pkgs.stdenv.hostPlatform.isDarwin;
in
{
  home.packages = with pkgs; [
    # imported to all systems
  ]
  ++ (lib.optionals (isGraphical || isDarwin) [
    # imported to all graphical systems
    cfspeedtest
    colmena
    comma
    gitleaks
    howfastly
    monocle
    python3
    rom
    yubikey-manager
  ])
  ++ (lib.optionals isGraphical [
    # imported to graphical linux machines
    beeper
    cider-2
    (obs-studio.override { browserSupport = false; })
    osu-lazer-bin
    pinentry-all
    remmina
    # zotero # FIXME: TODO: currently broken
  ])
  ++ (lib.optionals isDarwin [
    # imported only to macos machines
    cocoapods
    pinentry_mac
  ]);
}
