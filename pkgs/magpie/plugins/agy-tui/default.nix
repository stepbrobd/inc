{ mkMagpiePlugin }:

mkMagpiePlugin {
  id = "agy-tui";
  package = "@magpie-community/opencode-agy-tui-auth";
  version = "0.1.125";
  hash = "sha512-MemjU+uQRqHMPkzBEtHAbgY9baYkKklgUVliNmT5nY0MoVom/E3bH/rqANZ06j8gRuL8Vh0vLOlOEcRUgodNDw==";
  meta.description = "Magpie plugin that serves Antigravity models through the local agy TUI";
}
