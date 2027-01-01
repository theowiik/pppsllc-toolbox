# Releasing

Every tool ships on its own, with its own workflow in `.github/workflows/`:

| What | Workflow | How it ships | When |
| --- | --- | --- | --- |
| PPPSLLC Toolbox | `pppsllc-toolbox.yml` | Installers and signed updates, as the repository's **latest** release | When you run it by hand with "release" ticked |
| PPPSLLC Mozart | `pppsllc-mozart.yml` | Portable downloads (which the toolbox installs) as a `pppsllc-mozart-vX.Y.Z` release | When you push that tag, or run it by hand with "release" ticked |
| PPPSLLC Kubrick | `pppsllc-kubrick.yml` | The same, as a `pppsllc-kubrick-vX.Y.Z` release | The same |
| PPPSLLC CLI, PPPSLLC Mosh, PPPSLLC SFX | `docker-tools.yml` | Multi-arch images on `ghcr.io/theowiik/pppsllc-toolbox/<slug>` (`:latest`, `:sha-<sha>`) | Every push to `main` that passes the tests |

Every workflow also runs its tests on pull requests and pushes that touch its folder.
How the desktop downloads are built and kept portable is in [`../desktop/AGENTS.md`](../desktop/AGENTS.md#releases-and-portable-builds).

## PPPSLLC Toolbox

Actions ▸ PPPSLLC Toolbox ▸ Run workflow, tick "release".
No version bump: each release is `0.1.<run number>`, tagged `pppsllc-toolbox-<date>-<run number>`.

Installed copies update themselves from `releases/latest/download/latest.json`, so the toolbox's release must stay the repository's latest.
That's why the app releases are published with `make_latest: false`; keep it that way for anything else that releases here.

One-time setup: the updater's signing key.
Its public half is in `tauri.conf.json`; the private half must be the repository secret `PPPSLLC_TOOLBOX_SIGNING_PRIVATE_KEY`, or the release builds stop.
A new pair comes from `cargo tauri signer generate -w ~/.tauri/pppsllc-toolbox.key`; installed copies only accept updates signed with the key whose public half they shipped with, so keep the private key backed up.

## PPPSLLC Mozart and PPPSLLC Kubrick

Each app releases on its own; the steps are the same for both (shown for PPPSLLC Kubrick).
Never delete an old release: projects record the version that saved them, and PPPSLLC Toolbox installs old versions from there.

1. Bump `version` in the app's `desktop/pppsllc-kubrick/Cargo.toml` (the Nix package reads it from there).
2. Push a matching tag, or run its workflow by hand (Actions ▸ PPPSLLC Kubrick ▸ Run workflow) with "release" ticked, which tags the commit for you:

   ```sh
   git tag pppsllc-kubrick-v0.3.1
   git push origin pppsllc-kubrick-v0.3.1
   ```

The workflow refuses a tag that doesn't match `Cargo.toml`, and a version that's already released.
A change to `desktop/common/` touches both apps: release each one that should get it.
Once the release is out, the toolbox offers it to everyone.

## Docker tools

Nothing to do: merging to `main` publishes.
After an image's very first push, flip its package to **Public** once in the GitHub UI (profile ▸ Packages ▸ package settings), or anonymous pulls fail with 404.

## Checking a download

Every app and toolbox release carries build provenance: a signature saying which workflow, in this repository and from which commit, built each file.
Anyone can check a download with:

```sh
gh attestation verify pppsllc-kubrick-linux-x86_64.zip --repo theowiik/pppsllc-toolbox
```

## File names

Downloads are `<slug>-<os>-<arch>.<ext>` with no version in the name; [`naming.md`](naming.md#downloads) has the rule.
The toolbox looks for exactly `<app>-<os>-<arch>.zip`, so the packaging scripts in `desktop/packaging/` and `desktop/pppsllc-toolbox/src/library.rs` change together.
