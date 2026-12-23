{ mkMagpiePlugin }:

mkMagpiePlugin {
  id = "agy-tui";
  package = "@magpie-community/opencode-agy-tui-auth";
  version = "0.1.104";
  hash = "sha512-m/uZSQqL9IKUqeH+lCbHxNDBqQKsY+p92NGge5JM6ju4RVJkypDVxoZrASDGe7ScWBgOSo8EMHVzGHYp9jgL2Q==";
  meta.description = "Magpie plugin that serves Antigravity models through the local agy TUI";
}
