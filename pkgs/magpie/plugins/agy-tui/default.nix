{ mkMagpiePlugin }:

mkMagpiePlugin {
  id = "agy-tui";
  package = "@magpie-community/opencode-agy-tui-auth";
  version = "0.1.114";
  hash = "sha512-4Pqj7Rx6/wcLh1d6biSwtLFAtnz205Cz3uAfva48LTCJbFuf65AfUM7JBsssTUJeP+K/4w/5+H7PImjEnWC0lg==";
  meta.description = "Magpie plugin that serves Antigravity models through the local agy TUI";
}
