{ mkMagpiePlugin }:

mkMagpiePlugin {
  id = "agy-cli";
  package = "@magpie-community/opencode-agy-cli-auth";
  version = "0.1.270";
  hash = "sha512-K1LvUNtSGjAAJfjWh5oK4PXRHGFuKDuKBTdQkQtBlUteQPOydMFbs6cD5Q8y0Hg0dfnfRB6dR8IkNzrKk0ux4A==";
  meta.description = "Magpie plugin that serves Antigravity models through the local agy CLI";
}
