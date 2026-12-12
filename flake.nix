{
  description = "Windows 11 Win+Shift+S style unified screenshot and screen recording overlay for niri";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  };

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      packages = forAllSystems (pkgs: {
        default = pkgs.rustPlatform.buildRustPackage {
          pname = "niri-shift-s";
          version = "0.1.0";
          src = ./.;
          cargoLock.lockFile = ./Cargo.lock;

          nativeBuildInputs = [
            pkgs.pkg-config
            pkgs.wrapGAppsHook4
          ];

          buildInputs = [
            pkgs.gtk4
            pkgs.gtk4-layer-shell
            pkgs.glib
            pkgs.cairo
            pkgs.pango
            pkgs.gdk-pixbuf
            pkgs.librsvg
          ];

          preFixup = ''
            gappsWrapperArgs+=(
              --suffix PATH : "${pkgs.lib.makeBinPath [ pkgs.grim pkgs.wl-clipboard pkgs.libnotify pkgs.gpu-screen-recorder ]}"
            )
          '';

          meta = with pkgs.lib; {
            description = "Windows 11 Win+Shift+S style unified screenshot and screen recording overlay for niri";
            license = licenses.mit;
            platforms = platforms.linux;
            mainProgram = "niri-shift-s";
          };
        };
      });

      devShells = forAllSystems (pkgs: {
        default = pkgs.mkShell {
          nativeBuildInputs = [
            pkgs.cargo
            pkgs.rustc
            pkgs.pkg-config
            pkgs.rust-analyzer
          ];

          buildInputs = [
            pkgs.gtk4
            pkgs.gtk4-layer-shell
            pkgs.glib
            pkgs.cairo
            pkgs.pango
            pkgs.gdk-pixbuf
            pkgs.wl-clipboard
            pkgs.libnotify
            pkgs.gpu-screen-recorder
          ];
        };
      });
    };
}
