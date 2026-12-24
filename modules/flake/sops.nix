{ inputs, lib, ... }:

# generate .sops.yaml from blueprint
# nix eval --json .#sops | save -f .sops.yaml
let
  inherit (lib) attrNames attrValues concatMap elem escapeRegex filter unique;
  inherit (lib.blueprint) age hosts users;

  recipients = concatMap (x: x.age);
  editors = recipients (attrValues users);
  tagged = tag: filter (h: elem tag h.tags) (attrValues hosts);
  tags = unique (concatMap (h: h.tags) (attrValues hosts));

  rule = path_regex: age: { inherit path_regex; age = unique (editors ++ age); };
  file = path: age: lib.optional (builtins.pathExists "${inputs.self}/${path}") (rule "^${escapeRegex path}$" age);
in
{
  flake.sops = {
    stores.yaml.indent = 2;
    creation_rules =
      concatMap (h: file "hosts/${h}/secrets.yaml" (recipients [ hosts.${h} ])) (attrNames hosts)
      ++ concatMap (t: file "modules/nixos/${t}/secrets.yaml" (recipients (tagged t))) tags
      ++ file "pkgs/ysun/secrets.yaml" (recipients (tagged "ysun"))
      ++ file "pkgs/ranet3/trust.enc" (recipients (tagged "ranet3"))
      ++ file "lib/secrets.yaml" (recipients (attrValues hosts))
      ++ file "lib/terranix/secrets.yaml" [ age.ci ]
      ++ [ (rule ".*" [ ]) ];
  };
}
