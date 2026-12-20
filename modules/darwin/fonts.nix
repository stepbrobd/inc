{ pkgs, ... }:

{
  fonts.packages = with pkgs; [
    font-awesome
    furifont
    nerd-fonts.intone-mono
    san-francisco
  ];
}
