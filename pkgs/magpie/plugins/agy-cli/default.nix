{ mkMagpiePlugin }:

mkMagpiePlugin {
  id = "agy-cli";
  package = "@magpie-community/opencode-agy-cli-auth";
  version = "0.1.253";
  hash = "sha512-Bnxlut/sIc/EZA68uFd0dKkLk7z0hZhLBWBjlq/SF/f2p4jyBrr9fvlDPiAHgldQQKet49LEGFuxipGfHHOg8A==";
  meta.description = "Magpie plugin that serves Antigravity models through the local agy CLI";
}
