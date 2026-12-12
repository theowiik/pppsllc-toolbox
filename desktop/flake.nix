{
  description = "PPPSLLC Mozart and PPPSLLC Kubrick, two desktop apps by PPPSLLC that share one look and one code base";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});

      # Loaded at run time with dlopen: winit (window, keyboard), glow (OpenGL), cpal (ALSA).
      runtimeLibs =
        pkgs: with pkgs; [
          libGL
          libxkbcommon
          wayland
          libx11
          libxcursor
          libxi
          libxrandr
          alsa-lib
        ];

      # One app of the workspace: its binary, wrapped with the libraries it loads at run time,
      # after its tests (and pppsllc-common's) pass.
      app =
        pkgs: name: description:
        pkgs.rustPlatform.buildRustPackage {
          pname = name;
          version = (builtins.fromTOML (builtins.readFile ./${name}/Cargo.toml)).package.version;
          src = pkgs.lib.fileset.toSource {
            root = ./.;
            fileset = pkgs.lib.fileset.unions [
              ./Cargo.toml
              ./Cargo.lock
              ./common
              ./pppsllc-mozart/Cargo.toml
              ./pppsllc-mozart/src
              ./pppsllc-mozart/assets
              ./pppsllc-kubrick/Cargo.toml
              ./pppsllc-kubrick/src
              ./pppsllc-kubrick/assets
              ./pppsllc-kubrick/FORMAT.md
            ];
          };
          cargoLock.lockFile = ./Cargo.lock;
          cargoBuildFlags = [ "-p" name ];
          cargoTestFlags = [ "-p" name "-p" "pppsllc-common" ];
          nativeBuildInputs = with pkgs; [
            pkg-config
            makeWrapper
            rustPlatform.bindgenHook
          ];
          buildInputs = with pkgs; [
            alsa-lib
            ffmpeg
          ];
          # PPPSLLC Kubrick's tests make their media with the ffmpeg command-line tool.
          nativeCheckInputs = [ pkgs.ffmpeg ];
          postInstall = ''
            wrapProgram $out/bin/${name} --prefix LD_LIBRARY_PATH : ${pkgs.lib.makeLibraryPath (runtimeLibs pkgs)}
          '';
          meta = {
            inherit description;
            mainProgram = name;
          };
        };
    in
    {
      packages = forAllSystems (
        pkgs:
        let
          pppsllc-mozart = app pkgs "pppsllc-mozart" "Make music: a minimal FL Studio style DAW";
          pppsllc-kubrick = app pkgs "pppsllc-kubrick" "A lightweight video editor whose projects sync between devices";
        in
        {
          inherit pppsllc-mozart pppsllc-kubrick;
          # `nix build`: both apps in one result/bin.
          default = pkgs.symlinkJoin {
            name = "pppsllc-mozart-and-pppsllc-kubrick";
            paths = [
              pppsllc-mozart
              pppsllc-kubrick
            ];
          };
        }
      );

      devShells = forAllSystems (pkgs: {
        default = pkgs.mkShell {
          packages = with pkgs; [
            cargo
            rustc
            clippy
            rustfmt
            rust-analyzer
            pkg-config
            rustPlatform.bindgenHook
            ffmpeg
          ];
          buildInputs = with pkgs; [
            alsa-lib
            ffmpeg
          ];
          LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (runtimeLibs pkgs);
          RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";
        };
      });
    };
}
