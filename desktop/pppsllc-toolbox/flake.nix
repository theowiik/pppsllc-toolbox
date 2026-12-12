{
  description = "PPPSLLC Toolbox (pppsllc-toolbox): the app that installs, updates and starts the PPPSLLC apps";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      # Tauri on Linux: WebKitGTK for the window, OpenSSL for reqwest, and the GTK schemas and
      # icons a GTK app reads at run time.
      devShells = forAllSystems (pkgs: {
        default = pkgs.mkShell {
          packages = with pkgs; [
            cargo
            rustc
            clippy
            rustfmt
            rust-analyzer
            cargo-tauri
            pkg-config
          ];
          buildInputs = with pkgs; [
            openssl
            glib
            gtk3
            libsoup_3
            webkitgtk_4_1
            librsvg
          ];
          shellHook = ''
            export XDG_DATA_DIRS="${pkgs.gsettings-desktop-schemas}/share/gsettings-schemas/${pkgs.gsettings-desktop-schemas.name}:${pkgs.gtk3}/share/gsettings-schemas/${pkgs.gtk3.name}:${pkgs.adwaita-icon-theme}/share:$XDG_DATA_DIRS"
          '';
          RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";
        };
      });
    };
}
