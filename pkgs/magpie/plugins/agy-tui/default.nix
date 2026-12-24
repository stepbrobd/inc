{ mkMagpiePlugin }:

mkMagpiePlugin {
  id = "agy-tui";
  package = "@magpie-community/opencode-agy-tui-auth";
  version = "0.1.110";
  hash = "sha512-K8M7VWsjaNWmTB92T/tq7NLQOGKkGBXsSz11nDYsmdMEg6Gq/YOqm7zbXM6uMpVGgWJwLCJnf0pKW7Nuic4J1w==";
  meta.description = "Magpie plugin that serves Antigravity models through the local agy TUI";
}
