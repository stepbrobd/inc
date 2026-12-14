{ mkMagpiePlugin }:

mkMagpiePlugin {
  id = "agy-cli";
  package = "@magpie-community/opencode-agy-cli-auth";
  version = "0.1.257";
  hash = "sha512-eg+oLjJdi4SzMhgYFTyTp3mtmxIbkFbVtgViTMf7o2V8Zbe4JlXeTKrle1dYDvS8AyiK755K0IL7Uu7eSQUwTA==";
  meta.description = "Magpie plugin that serves Antigravity models through the local agy CLI";
}
