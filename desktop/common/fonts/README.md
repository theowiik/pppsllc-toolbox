# Fonts

The interface font of both apps (and of PPPSLLC Toolbox) is Geist 1.9.2 by Vercel (https://vercel.com/font), under the SIL Open Font License 1.1 (`OFL.txt`, from https://github.com/vercel/geist-font).
The files are unmodified copies from the nixpkgs package `geist-font`.

| File | Used for | In egui |
| --- | --- | --- |
| `Geist-Regular.ttf` | All interface text | `FontFamily::Proportional` |
| `Geist-SemiBold.ttf` | Headings and emphasis | `theme::bold()` |
| `GeistMono-Regular.ttf` | Times, numbers, shortcuts | `FontFamily::Monospace` |
| `GeistMono-SemiBold.ttf` | Emphasized times and numbers | `theme::mono_bold()` |

egui's own fonts stay behind Geist in every family, for the symbols Geist doesn't have.
