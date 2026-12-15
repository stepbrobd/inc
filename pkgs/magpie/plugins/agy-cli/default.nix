{ mkMagpiePlugin }:

mkMagpiePlugin {
  id = "agy-cli";
  package = "@magpie-community/opencode-agy-cli-auth";
  version = "0.1.262";
  hash = "sha512-X8+tEZjhQO5KiZXg9t8J+X6cNuj0piGN0rum3QlQHK1BhMcVLf15/+8x1+1KLm10UQRtj/wUsm0t+meGI1KgiQ==";
  meta.description = "Magpie plugin that serves Antigravity models through the local agy CLI";
}
