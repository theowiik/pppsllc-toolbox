# Naming

Every tool has two names: the **display name** people see, and the **slug** used everywhere in code.
The slug always follows from the display name, so seeing one tells you the other.

## The rule

1. **Display name**: `PPPSLLC` plus a Title Case name: `PPPSLLC Kubrick`.
   Desktop apps, the big creative ones, are named after a famous artist of their field; command-line tools and websites say what they do.
2. **Slug**: the display name in lowercase, spaces become hyphens, apostrophes and dots dropped: `pppsllc-kubrick`.
3. **Everything technical is the slug**: the folder, package or crate, binary or command, Docker image and compose service, wrapper script, workflow file, app id `com.pppsllc.<slug>`, and release files.

Language rules that can't take hyphens get the same words in their own style: `pppsllc_cli` (Python), `PppsllcMosh` (Ruby), `PPPSLLC_SFX_PORT` (environment variables).
"Peter" is never a name on its own: he is the first word of the company, so everything carries the whole short form.

## The company

| Form | Use |
| --- | --- |
| Peter Photo's Photo Services LLC | The full, lore-accurate name |
| **PPPSLLC** | The short form, always one word: never "PPPS LLC"; the first word of every tool's name |
| `pppsllc` | Slug: the repository `pppsllc-toolbox`, every tool's slug, app ids `com.pppsllc.<slug>` |

## The tools

| Display name | Slug | Named after | Where | Kind |
| --- | --- | --- | --- | --- |
| PPPSLLC Toolbox | `pppsllc-toolbox` | The repository: it *is* the toolbox | `desktop/pppsllc-toolbox/` | Desktop app that installs and updates the others |
| PPPSLLC Mozart | `pppsllc-mozart` | Wolfgang Amadeus Mozart, composer | `desktop/pppsllc-mozart/` | Desktop app: make music (a DAW) |
| PPPSLLC Kubrick | `pppsllc-kubrick` | Stanley Kubrick, film director | `desktop/pppsllc-kubrick/` | Desktop app: edit video |
| PPPSLLC CLI | `pppsllc-cli` | What it is | `cli/pppsllc-cli/` | Docker command |
| PPPSLLC Mosh | `pppsllc-mosh` | What it does (datamosh) | `cli/pppsllc-mosh/` | Docker command |
| PPPSLLC SFX | `pppsllc-sfx` | What it finds | `web/pppsllc-sfx/` | Docker website |
| – | `pppsllc-common` | – | `desktop/common/` | The code PPPSLLC Mozart and PPPSLLC Kubrick share; not a product |

The folder above a tool says what kind it is (`desktop/`, `cli/`, `web/`), so it isn't repeated in the slug.
`desktop/common/` is the one folder without the prefix: it is a library, not a product.
A new desktop app picks its artist the same way: a painter for an image editor, say.

## Downloads

Release files are `<slug>-<os>-<arch>.<ext>`, with Rust's names for the system (`windows`, `macos`, `linux`; `x86_64`, `aarch64`):

```text
pppsllc-mozart-linux-x86_64.AppImage
pppsllc-kubrick-macos-aarch64.zip
pppsllc-kubrick-windows-x86_64.zip
pppsllc-toolbox-windows-x86_64-setup.exe
```

There's no version in the file name: the release it belongs to has it, the names stay predictable for the toolbox, and the toolbox's own `releases/latest/download/<file>` links never go stale.
Every file belongs to one tool: there are no bundles of several.
Release tags are `<slug>-v<version>` (`pppsllc-mozart-v0.3.0`), or `pppsllc-toolbox-<date>-<run>` for the toolbox, which releases on every manual run.

## Old names

These names are gone; anything still using them is a bug:

| Old | New |
| --- | --- |
| PPPS LLC | PPPSLLC |
| Peter's Toolbox, the launcher, `launcher/` | PPPSLLC Toolbox, `desktop/pppsllc-toolbox/` |
| Peter Suite, `peter-suite/`, `peter-suite-v` tags | No group name: `desktop/` holds the apps, and each releases on its own |
| Peter Studio, music maker, `peter-studio`, `music-maker` | PPPSLLC Mozart, `pppsllc-mozart` |
| Peter Video Editor, video editor, `peter-video-editor`, `video-editor` | PPPSLLC Kubrick, `pppsllc-kubrick` |
| Peter CLI, `peter-cli`, `./peter` | PPPSLLC CLI, `pppsllc-cli`, `bin/pppsllc-cli` |
| Peter Mosh, datamosh, `peter-mosh`, `./mosh` | PPPSLLC Mosh, `pppsllc-mosh`, `bin/pppsllc-mosh` |
| Peter SFX, sfx zzzone, `peter-sfx`, `sfx-zzzone` | PPPSLLC SFX, `pppsllc-sfx` |
| `peter-common` | `pppsllc-common` |

A few old names stay on purpose, because files people already have depend on them:
PPPSLLC Kubrick's project format id `video-editor-project` (old projects would stop opening), its old projects folder `video-projects` (used while it exists, since saved settings point into it), and the code that moves old folders to their new names (`~/Music/music-maker`, and the `peter-suite/video-editor` settings folder).
"Datamosh" is still the word for the effect itself.
