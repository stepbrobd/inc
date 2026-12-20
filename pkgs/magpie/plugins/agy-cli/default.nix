{ mkMagpiePlugin }:

mkMagpiePlugin {
  id = "agy-cli";
  package = "@magpie-community/opencode-agy-cli-auth";
  version = "0.1.272";
  hash = "sha512-LaCoCq/gkgG76vShCd5DgT+TlXquDAmZVGO4FokyTyGxC+PBO/UTrUNxMbsQXcUgf7fr+HPjPKYPBDsIUlicAw==";
  meta.description = "Magpie plugin that serves Antigravity models through the local agy CLI";
}
