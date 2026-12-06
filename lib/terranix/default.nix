/* @ts: import type { Lib } from "../type.nix.d.ts"; */
# @ts: { lib: Lib }
{ lib }:

let
  # cloudflare common ACNS settings
  acns = {
    nameservers = {
      type = "custom.account";
      ns_set = 1;
    };
    multi_provider = false;
    secondary_overrides = false;
    soa = {
      mname = "ns.ysun.co";
      rname = "ysun.duck.com";
      refresh = 10000;
      retry = 2400;
      expire = 604800;
      min_ttl = 60;
      ttl = 3600;
    };
    ns_ttl = 86400;
    zone_mode = "standard";
    flatten_all_cnames = false;
    internal_dns = { };
  };

  # cloudflare addrs assigned to ACNS set 1
  # see GET /accounts/:id/custom_ns
  acnsHosts = {
    "ysun.co" = { ipv4 = "162.159.8.203"; ipv6 = "2400:cb00:2049:1::a29f:8cb"; };
    "ysun.fr" = { ipv4 = "198.41.223.166"; ipv6 = "2400:cb00:2049:1::c629:dfa6"; };
    "ysun.jp" = { ipv4 = "173.245.58.44"; ipv6 = "2400:cb00:2049:1::adf5:3a2c"; };
    "ysun.us" = { ipv4 = "162.159.9.176"; ipv6 = "2400:cb00:2049:1::a29f:9b0"; };
  };
in
rec {
  # default settings for terraform block
  terraform = {
    backend = rec {
      r2 = s3;
      s3 = {
        terraform.backend.s3 = {
          region = "auto";
          bucket = "terraform";
          key = "github.com/stepbrobd/inc/terraform.tfstate";
          endpoints.s3 = "https://6ff6fca6d9ffe9c77dd15a9095076b3b.eu.r2.cloudflarestorage.com";
          encrypt = true;
          use_lockfile = true;
          skip_credentials_validation = true;
          skip_metadata_api_check = true;
          skip_region_validation = true;
          skip_requesting_account_id = true;
          skip_s3_checksum = true;
          use_path_style = true;
        };
      };
    };
  };

  # default settings for provider block
  provider = {
    arin = {
      terraform.required_providers.arin.source = "stepbrobd/arin";
      provider.arin = {
        org_handle = "STEPB";
        api_key = ''''${data.sops_file.secrets.data["arin.api_key"]}'';
      };
    };

    # currently only used for fastly object storage
    # https://github.com/fastly/terraform-provider-fastly/blob/main/docs/guides/fastly_object_storage.md
    aws = {
      terraform.required_providers.aws.source = "hashicorp/aws";
      # this provider authenticates with keys that terranix creates
      # `tofu apply -target=fastly_object_storage_access_keys.admin`
      resource.fastly_object_storage_access_keys.admin = {
        description = "Admin key for Terranix AWS provider.";
        permission = "read-write-admin";
      };
      provider.aws =
        let
          mkRegion = alias: region: {
            inherit alias region;
            access_key = tfRef "fastly_object_storage_access_keys.admin.access_key_id";
            secret_key = tfRef "fastly_object_storage_access_keys.admin.secret_key";
            s3_use_path_style = true;
            skip_credentials_validation = true;
            skip_metadata_api_check = true;
            skip_region_validation = true;
            skip_requesting_account_id = true;
            endpoints = [{ s3 = "https://${region}.object.fastlystorage.app"; }];
          };
        in
        [
          (mkRegion "iad" "us-east-1") # cache
          (mkRegion "fra" "eu-central-1") # backup
        ];
    };


    cloudflare = {
      terraform.required_providers.cloudflare.source = "cloudflare/cloudflare";
      provider.cloudflare = {
        email = ''''${data.sops_file.secrets.data["cloudflare.email"]}'';
        api_key = ''''${data.sops_file.secrets.data["cloudflare.api_key"]}'';
      };
    };

    fastly = {
      terraform.required_providers.fastly.source = "fastly/fastly";
      provider.fastly.api_key = ''''${data.sops_file.secrets.data["fastly.api_key"]}'';
    };

    sops = {
      terraform.required_providers.sops.source = "carlpett/sops";
      provider.sops = { };
      data.sops_file.secrets.source_file = "${./secrets.yaml}";
    };

    tailscale = {
      terraform.required_providers.tailscale.source = "tailscale/tailscale";
      provider.tailscale = {
        tailnet = ''''${data.sops_file.secrets.data["tailscale.tailnet"]}'';
        oauth_client_id = ''''${data.sops_file.secrets.data["tailscale.client_id"]}'';
        oauth_client_secret = ''''${data.sops_file.secrets.data["tailscale.client_secret"]}'';
      };
    };
  };

  # helper functions
  tfRef = ref: "\${${ref}}";

  # cf r2 helper
  mkBucket = config: {
    account_id = ''''${data.sops_file.secrets.data["cloudflare.account_id"]}'';
  } // config;

  # cf dns helper
  mkZone = config: {
    account.id = ''''${data.sops_file.secrets.data["cloudflare.account_id"]}'';
    type = "full";
    paused = false;
    # for some reason only works with enterprise zones
    # even though ACNS is enabled
    # vanity_name_servers = [
    #   "ns.ysun.co"
    #   "ns.ysun.fr"
    #   "ns.ysun.jp"
    #   "ns.ysun.us"
    # ];
  } // config;
  acnsSettings = {
    account_id = ''''${data.sops_file.secrets.data["cloudflare.account_id"]}'';
  } // { zone_defaults = acns; };
  mkZoneDnsSettings = zone: {
    zone_id = ''''${data.sops_file.secrets.data["cloudflare.zone_id.${zone}"]}'';
  } // acns;

  zoneSettings = {
    # tls / transport
    ssl = "strict";
    always_use_https = "on";
    min_tls_version = "1.3";
    "0rtt" = "on"; # implies tls 1.3 + 0-rtt
    automatic_https_rewrites = "on";
    opportunistic_encryption = "on";
    opportunistic_onion = "on";
    ech = "on";
    pq_keyex = "on";
    tls_client_auth = "off";

    # security
    security_level = "medium";
    security_header.strict_transport_security = {
      enabled = true;
      max_age = 31536000;
      include_subdomains = true;
      preload = true;
      nosniff = true;
    };
    challenge_ttl = 1800;
    browser_check = "on";
    waf = "off";
    privacy_pass = "on";
    email_obfuscation = "on";
    hotlink_protection = "off";
    server_side_exclude = "on";
    replace_insecure_js = "on";

    # performance / protocol
    brotli = "on";
    early_hints = "on";
    http3 = "on";
    websockets = "on";
    ipv6 = "on";
    rocket_loader = "off";

    # caching
    cache_level = "aggressive";
    browser_cache_ttl = 14400;
    development_mode = "off";
    always_online = "off";

    # network / headers / misc
    ip_geolocation = "on";
    pseudo_ipv4 = "off";
    max_upload = 100;

    # cf api rejects even tho dashboard have `editable=true`:
    #   ciphers (1023 acm required)
    #   tls_1_3=zrt (83182 non-idempotent),
    #   orange_to_orange (1024),
    #   visitor_ip (1025),
    #   log_to_cloudflare + filter_logs_to_cloudflare (1057 logs entitlement)
  };

  # "<slug>_cf_settings_<setting_id>"
  # e.g. "co_ysun_cf_settings_ssl"
  mkZoneSettingResources = zone:
    lib.mapAttrs'
      (setting: value: lib.nameValuePair "${lib.zoneSlug zone}_cf_settings_${setting}" {
        zone_id = ''''${data.sops_file.secrets.data["cloudflare.zone_id.${zone}"]}'';
        setting_id = setting;
        inherit value;
      })
      zoneSettings;

  forZone = zone: lib.mapAttrs (_: record: mkRecord zone record);

  mkFQDN =
    zone: name:
    if name == "@" || name == zone then zone
    else if lib.hasSuffix ".${zone}" name then name
    else "${name}.${zone}";

  mkRecord =
    zone: record: {
      zone_id = ''''${data.sops_file.secrets.data["cloudflare.zone_id.${zone}"]}'';
      ttl = 1;
    } // record // {
      name = mkFQDN zone record.name;
    };
  # address records of the ACNS host ns.<zone> all zones in the account delegates to these
  mkAcnsRecord =
    zone: prefix:
    let
      host = acnsHosts.${zone};
      record = type: content: {
        inherit type content;
        proxied = false;
        name = "ns";
        # destroy will break resolution of all zones
        lifecycle.prevent_destroy = true;
      };
    in
    forZone zone {
      "${prefix}_ns_v4" = record "A" host.ipv4;
      "${prefix}_ns_v6" = record "AAAA" host.ipv6;
    };
  mkPersonalSiteRebind =
    overrides: {
      type = "CNAME";
      proxied = false;
      content = "ysun.co";
      comment = "CNAME Rebind - Personal Site";
    } // overrides;

  # this *should* work with v6 rDNS zones but only 1 level
  mkRdnsWildcard =
    zone: prefix: forZone zone {
      "${prefix}_wildcard" = {
        type = "PTR";
        proxied = false;
        name = "*";
        content = "ysun.co";
        comment = "AS10779/AS18932 - Wildcard PTR";
      };
    };

  # cf helpers for adding purelymail records
  mkPurelyMailRecord =
    let
      comment = "Purelymail - Custom Domain";
      ownership = ''"purelymail_ownership_proof=1559fbc37e4cd506bdc8f5737c3f951d0229b1b32c0d72b38d11f40fc9b00676d25a724c5904a7ba1440d46529b3ac8b5101208d5d96a01d2941ed1bd77ed7df"'';
    in
    zone: prefix: forZone zone {
      "${prefix}_purelymail_mx" = {
        inherit comment;
        type = "MX";
        proxied = false;
        name = "@";
        content = "mailserver.purelymail.com";
        priority = 10;
      };
      "${prefix}_purelymail_spf" = {
        inherit comment;
        type = "TXT";
        proxied = false;
        name = "@";
        content = ''"v=spf1 include:_spf.purelymail.com ~all"'';
      };
      "${prefix}_purelymail_ownership" = {
        inherit comment;
        type = "TXT";
        proxied = false;
        name = "@";
        content = ownership;
      };
      "${prefix}_purelymail_dkim1" = {
        inherit comment;
        type = "CNAME";
        proxied = false;
        name = "purelymail1._domainkey";
        content = "key1.dkimroot.purelymail.com";
      };
      "${prefix}_purelymail_dkim2" = {
        inherit comment;
        type = "CNAME";
        proxied = false;
        name = "purelymail2._domainkey";
        content = "key2.dkimroot.purelymail.com";
      };
      "${prefix}_purelymail_dkim3" = {
        inherit comment;
        type = "CNAME";
        proxied = false;
        name = "purelymail3._domainkey";
        content = "key3.dkimroot.purelymail.com";
      };
      "${prefix}_purelymail_dmarc" = {
        inherit comment;
        type = "CNAME";
        proxied = false;
        name = "_dmarc";
        content = "dmarcroot.purelymail.com";
      };
    };
}
