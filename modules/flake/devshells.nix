{
  perSystem = { pkgs, inputs', ... }: {
    devShells.default = pkgs.mkShell {
      packages = with pkgs; [
        # from local overlay
        colmena

        direnv
        git
        nix-direnv
        nixpkgs-fmt
        openssh
        sops

        fastly

        inputs'.terranix.packages.default
        opentofu
      ];
    };
  };
}
