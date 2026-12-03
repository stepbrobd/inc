{ lib, ... }:

{
  config.system.activationScripts.extraActivation.text = ''
    if [[ "$(systemsetup -getremotelogin | sed 's/Remote Login: //')" == "Off" ]]; then
      launchctl load -w /System/Library/LaunchDaemons/ssh.plist
    fi
  '';

  # TODO: FIXME: drop this once nix-darwin adds this key type
  options.services.openssh.hostKeys = lib.mkOption {
    type = lib.types.listOf (lib.types.submodule {
      options.type = lib.mkOption { type = lib.types.enum [ "mldsa44-ed25519" ]; };
    });
  };

  config.services.openssh = {
    hostKeys = [
      { type = "ed25519"; path = "/etc/ssh/ssh_host_ed25519_key"; }
      { type = "mldsa44-ed25519"; path = "/etc/ssh/ssh_host_mldsa44_ed25519_key"; }
    ];

    extraConfig = ''
      HostCertificate                 /etc/ssh/ssh_host_ed25519_key-cert.pub
      HostCertificate                 /etc/ssh/ssh_host_mldsa44_ed25519_key-cert.pub
      TrustedUserCAKeys               /etc/ssh/ca.pub

      ChallengeResponseAuthentication no
      KbdInteractiveAuthentication    no
      PasswordAuthentication          no
      PermitRootLogin                 no
      StrictModes                     yes
      UsePAM                          yes

      LoginGraceTime                  30
      MaxAuthTries                    5
      MaxStartups                     10:30:60
      PerSourceMaxStartups            1
      AllowAgentForwarding            no
    '';
  };

  config.environment.etc."ssh/ca.pub".text = lib.blueprint.ssh.ca;

  config.environment.etc."ssh/sshd_config".text = ''
    Include            /etc/ssh/sshd_config.d/*
    AuthorizedKeysFile .ssh/authorized_keys
  '' + (
    let
      kex = lib.concatStringsSep "," [
        "mlkem768x25519-sha256"
        "sntrup761x25519-sha512"
        "sntrup761x25519-sha512@openssh.com"
      ];
      cipher = lib.concatStringsSep "," [
        "chacha20-poly1305@openssh.com"
        "aes256-gcm@openssh.com" # servercat has no chacha20
      ];
      mac = lib.concatStringsSep "," [
        "hmac-sha2-512-etm@openssh.com"
        "hmac-sha2-256-etm@openssh.com"
      ];
    in
    ''
      KexAlgorithms ${kex}
      Ciphers       ${cipher}
      Macs          ${mac}
    ''
  );
}
