{ mkMagpiePlugin }:

mkMagpiePlugin {
  id = "agy-cli";
  package = "@magpie-community/opencode-agy-cli-auth";
  version = "0.1.273";
  hash = "sha512-Ou5pkqtVOU9OQfe+h58mdFzMOGfovfjeDe7GY0w22Zc/0cGiLltjhH51WJ1YMj6qrjdVVLQw/It+VDNYt0cHwg==";
  meta.description = "Magpie plugin that serves Antigravity models through the local agy CLI";
}
