{
  description = "subline: an opinionated, touch-first Wayland desktop";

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
        default = subline;
        # The conversion engines by themselves, for a cargo build (tools/dev/ime-data.sh).
        ime-data = pkgs.callPackage ./nix/ime-data.nix { };
        # The machine tools/vm.sh runs a working tree in.
        vm =
          (nixpkgs.lib.nixosSystem {
            inherit (pkgs.stdenv.hostPlatform) system;
            modules = [ (import ./nix/vm.nix { inherit self; }) ];
          }).config.system.build.vm;
      });

      overlays.default = final: _: { subline = final.callPackage ./nix/package.nix { }; };

      nixosModules.default = import ./nix/module.nix self;

      checks = forAll (pkgs: { subline = self.packages.${pkgs.stdenv.hostPlatform.system}.subline; });

      devShells = forAll (pkgs: {
        default = pkgs.mkShell {
          inputsFrom = [ self.packages.${pkgs.stdenv.hostPlatform.system}.subline ];
          packages = with pkgs; [
            adwaita-icon-theme
            cargo-nextest
            clippy
            rust-analyzer
            patchelf
          ];
          # cargo run opens these at run time (EGL).
          LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (
            with pkgs;
            [
              libGL
              wayland
              libxkbcommon
            ]
          );
          # What nix/package.nix's postFixup adds to the binary's rpath: tools/dev/swap.sh gives a
          # cargo build the same, to run in the session.
          SUBLINE_RPATH = pkgs.lib.makeLibraryPath (
            with pkgs;
            [
              libGL
              wayland
              libxkbcommon
              linux-pam
              libpulseaudio
            ]
          );
          # What wrapGAppsHook4 puts on the settings app's XDG_DATA_DIRS: tools/dev/swap.sh gives a
          # cargo build the same.
          SUBLINE_SCHEMAS = pkgs.lib.concatMapStringsSep ":" (p: "${p}/share/gsettings-schemas/${p.name}") [
            pkgs.gtk4
            pkgs.gsettings-desktop-schemas
          ];
        };
      });
    };
}
