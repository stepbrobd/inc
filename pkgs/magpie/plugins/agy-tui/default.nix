{ mkMagpiePlugin }:

mkMagpiePlugin {
  id = "agy-tui";
  package = "@magpie-community/opencode-agy-tui-auth";
  version = "0.1.102";
  hash = "sha512-EcrQShevvKy9VXrTRk4LAsOfxr5z+FGiq7IDZZt5h4ZbGxYRlzH8KqboR1JeZaJ6Gl3A+rOa2YtMDGL7M2xfbw==";
  meta.description = "Magpie plugin that serves Antigravity models through the local agy TUI";
}
