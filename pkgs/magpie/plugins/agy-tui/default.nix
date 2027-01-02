{ mkMagpiePlugin }:

mkMagpiePlugin {
  id = "agy-tui";
  package = "@magpie-community/opencode-agy-tui-auth";
  version = "0.1.130";
  hash = "sha512-rlY2B6HIAQ/DBnLcrx1UxjeqFXSv0i7IUzI9ghlmPHPiCrxrpEuWzOAuzLTBCWNmQKJlBD58w7TD7P45pEmlUg==";
  meta.description = "Magpie plugin that serves Antigravity models through the local agy TUI";
}
