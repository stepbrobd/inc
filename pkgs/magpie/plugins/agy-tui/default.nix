{ mkMagpiePlugin }:

mkMagpiePlugin {
  id = "agy-tui";
  package = "@magpie-community/opencode-agy-tui-auth";
  version = "0.1.115";
  hash = "sha512-BZyo9H5tp4nsq02BlzfWQ95mSM1m4AOCtdA3DYy+zUrFJUjdsBHFdkEJy2Gkymna6iouCSNfmhCm9CeKOxhHNg==";
  meta.description = "Magpie plugin that serves Antigravity models through the local agy TUI";
}
