{ newHost, ... }:

newHost {
  name = "Noches";
  hostName = "noches";
  platform = "x86_64-linux";
  os = "nixos";
  provider = "owned";
  providerName = "HPE ProLiant DL380 Gen 10";
  type = "server";
  tags = [ ]; # retag CI after moving this into colo
  age = [
    # TODO: add pq key once powered on
    "age1zsyu735fpj4dkcmhnajsgl2hlqt89ezmgjwm4ntltd8f2t26a5yqqwhpg4"
  ];
  meta = { city = "Grenoble"; region = "FR-ARA"; country = "FR"; continent = "Europe"; postal = "38000"; };
}
