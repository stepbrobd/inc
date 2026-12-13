{ mkMagpiePlugin }:

mkMagpiePlugin {
  id = "agy-cli";
  package = "@magpie-community/opencode-agy-cli-auth";
  version = "0.1.255";
  hash = "sha512-xxQVxwV1NO/OunDxNz2RYCoIvQR8BnPr5FUYjEhZeXhQe2Z8ES4RKwnVxmroeYY59QqYD2sPBa0oZNV52fcMFQ==";
  meta.description = "Magpie plugin that serves Antigravity models through the local agy CLI";
}
