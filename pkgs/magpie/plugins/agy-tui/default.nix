{ mkMagpiePlugin }:

mkMagpiePlugin {
  id = "agy-tui";
  package = "@magpie-community/opencode-agy-tui-auth";
  version = "0.1.129";
  hash = "sha512-LFkVkGE2XbUNvUR/5g8bch0xlGuECnchWqBDD+wQeaDBrMe9zaZnaIGI0pgm8r3fBr21azm2CQx6w906TCL/vQ==";
  meta.description = "Magpie plugin that serves Antigravity models through the local agy TUI";
}
