{ terraform-providers, buildGoLatestModule }:

(terraform-providers.mkProvider {
  owner = "stepbrobd";
  repo = "terraform-provider-arin";
  rev = "v2026.1208.0";
  hash = "sha256-no3mF9wJo4UnH1LtU9KWaPYbFN9uobf8p8J/fdKjzgg=";
  vendorHash = "sha256-qK6uob4Bk5yO269Ibr0LP4PP3t2ln/OxQWgXNgHm+9I=";
  spdx = "MIT";
  mkProviderGoModule = buildGoLatestModule;
  provider-source-address = "registry.terraform.io/stepbrobd/arin";
}).overrideAttrs (prev: {
  subPackages = [ "cmd/terraform-provider-arin" ];
  passthru = (prev.passthru or { }) // {
    autobump = true;
    autobumpArgs = [ "--override-filename" "pkgs/terraform-provider-arin/default.nix" ];
    updateScript = null;
  };
})
