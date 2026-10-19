{
  description = "subline: a touch-first Wayland compositor";

  # rust-version 1.95 and edition 2024: nixos-unstable's rustc has to be at least that.
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAll = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      packages = forAll (pkgs: rec {
        subline = pkgs.callPackage ./nix/package.nix { };
        subline-tts = pkgs.callPackage ./nix/voice.nix { inherit subline; };
        default = subline;
      });

      overlays.default = final: _: { subline = final.callPackage ./nix/package.nix { }; };

      nixosModules.default = import ./nix/module.nix self;

      checks = forAll (pkgs: { subline = self.packages.${pkgs.stdenv.hostPlatform.system}.subline; });

      devShells = forAll (pkgs: {
        default = pkgs.mkShell {
          inputsFrom = [ self.packages.${pkgs.stdenv.hostPlatform.system}.subline ];
          packages = with pkgs; [
            clippy
            rust-analyzer
          ];
          # cargo run opens these at run time (nested in winit, EGL).
          LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (
            with pkgs;
            [
              libGL
              wayland
              libxkbcommon
            ]
          );
        };
      });
    };
}
