{ mkMagpiePlugin }:

mkMagpiePlugin {
  id = "agy-tui";
  package = "@magpie-community/opencode-agy-tui-auth";
  version = "0.1.112";
  hash = "sha512-z9urFdR9KOJDFM6iIxJavwpTgTYF0UDcqK0fSSv2G1jlILI/LzapeJqPpoW33+fB6i2BttaODwdXX4Dp+mBf9A==";
  meta.description = "Magpie plugin that serves Antigravity models through the local agy TUI";
}
