{ mkMagpiePlugin }:

mkMagpiePlugin {
  id = "agy-cli";
  package = "@magpie-community/opencode-agy-cli-auth";
  version = "0.1.263";
  hash = "sha512-JcsPUED1GTyRebF/f7uMBxBTHJ3Pe+LStw5ZnFNNWAUMqdpnIPH07SU96LvAKEqXxSf4hmROot64CluL1TIIag==";
  meta.description = "Magpie plugin that serves Antigravity models through the local agy CLI";
}
