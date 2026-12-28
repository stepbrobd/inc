{ mkMagpiePlugin }:

mkMagpiePlugin {
  id = "agy-tui";
  package = "@magpie-community/opencode-agy-tui-auth";
  version = "0.1.118";
  hash = "sha512-SzS62kdf7VJOKAJ+gH/Q3Hd8pFw9mEAflyqzDB/DxOR2v3MDggZL4UIRIMNXwLqw022QwR99zMi4WfVLVOP5Lg==";
  meta.description = "Magpie plugin that serves Antigravity models through the local agy TUI";
}
