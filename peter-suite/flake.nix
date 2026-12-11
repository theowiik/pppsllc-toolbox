{
  description = "peter suite: a music maker and a video editor that share one look and one code base";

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

      # The whole workspace in one build, so the shared dependencies compile once.
      suite =
        pkgs:
        pkgs.rustPlatform.buildRustPackage {
          pname = "peter-suite";
          version = "0.2.0";
          src = pkgs.lib.fileset.toSource {
            root = ./.;
            fileset = pkgs.lib.fileset.unions [
              ./Cargo.toml
              ./Cargo.lock
              ./common
              ./music-maker/Cargo.toml
              ./music-maker/src
              ./video-editor/Cargo.toml
              ./video-editor/src
              ./video-editor/assets
              ./video-editor/FORMAT.md
            ];
          };
          cargoLock.lockFile = ./Cargo.lock;
          cargoBuildFlags = [ "--workspace" ];
          cargoTestFlags = [ "--workspace" ];
          nativeBuildInputs = with pkgs; [
            pkg-config
            makeWrapper
            rustPlatform.bindgenHook
          ];
          buildInputs = with pkgs; [
            alsa-lib
            ffmpeg
          ];
          # The video editor's tests make their media with the ffmpeg command-line tool.
          nativeCheckInputs = [ pkgs.ffmpeg ];
          postInstall = ''
            for bin in music-maker video-editor; do
              wrapProgram $out/bin/$bin --prefix LD_LIBRARY_PATH : ${pkgs.lib.makeLibraryPath (runtimeLibs pkgs)}
            done
          '';
          meta.description = "A music maker and a video editor that share one look and one code base";
        };

      # The same build, started as one app or the other by `nix run`.
      app =
        pkgs: name: description:
        (suite pkgs).overrideAttrs (old: {
          meta = old.meta // {
            inherit description;
            mainProgram = name;
          };
        });
    in
    {
      packages = forAllSystems (pkgs: {
        default = suite pkgs;
        music-maker = app pkgs "music-maker" "Make music: a minimal FL Studio style DAW";
        video-editor = app pkgs "video-editor" "A lightweight video editor whose projects sync between devices";
      });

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
