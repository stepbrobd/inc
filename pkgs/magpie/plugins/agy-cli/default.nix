{ mkMagpiePlugin }:

mkMagpiePlugin {
  id = "agy-cli";
  package = "@magpie-community/opencode-agy-cli-auth";
  version = "0.1.251";
  hash = "sha512-pj02x4AsYmbMCqYCqzfQhgqff7SeX568bHGwB+Ngyovke9tbLB9GXAV2DlOIGc2JAyPM1sP/Yz178h6VVOB/mw==";
  meta.description = "Magpie plugin that serves Antigravity models through the local agy CLI";
}
