{ mkMagpiePlugin }:

mkMagpiePlugin {
  id = "agy-tui";
  package = "@magpie-community/opencode-agy-tui-auth";
  version = "0.1.128";
  hash = "sha512-/w/PJkOi+eMFcKEGZjIXoLkEW45IkXQMj27fdC7VwZkcT6qi0+WOAmaCJN1okwnfyZ/c8Jk+TE8vhqM4G2jaIQ==";
  meta.description = "Magpie plugin that serves Antigravity models through the local agy TUI";
}
