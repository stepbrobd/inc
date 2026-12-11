{ mkMagpiePlugin }:

mkMagpiePlugin {
  id = "agy-cli";
  package = "@magpie-community/opencode-agy-cli-auth";
  version = "0.1.250";
  hash = "sha512-8zMWeVPVeoxmRZ1tCLKNws1yUVlvgst0B8XPRR25vUZu0YHcyT4FZ7OgRrkYqFL1rDmz7uFZiszoOt32weHwCw==";
  meta.description = "Magpie plugin that serves Antigravity models through the local agy CLI";
}
