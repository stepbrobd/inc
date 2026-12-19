{ mkMagpiePlugin }:

mkMagpiePlugin {
  id = "agy-cli";
  package = "@magpie-community/opencode-agy-cli-auth";
  version = "0.1.269";
  hash = "sha512-G+fGfCsQS0BT5Obx8cK0r/AuNR3b8DMYC04QYyj4OIxz/8fYmFM3CUVispGRwXnwIgLsr2EvRgl/HsdyFY3Nuw==";
  meta.description = "Magpie plugin that serves Antigravity models through the local agy CLI";
}
