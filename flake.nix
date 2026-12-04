{
  description = "SongNotes controller";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" ];
      forAll = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      # The prebuilt release (packaging/nix/release.json): `songnotes-controller` with the desktop entry and icons,
      # `songnotes-controller-standalone` with only the binary.
      packages = forAll (pkgs: rec {
        songnotes-controller = pkgs.callPackage ./packaging/nix/package.nix { };
        songnotes-controller-standalone = pkgs.callPackage ./packaging/nix/package.nix { desktop = false; };
        default = songnotes-controller;
      });

      apps = forAll (pkgs: {
        default = {
          type = "app";
          program = "${self.packages.${pkgs.stdenv.hostPlatform.system}.songnotes-controller}/bin/songnotes-controller";
          meta.description = "SongNotes controller, the desktop app";
        };
      });
    };
}
