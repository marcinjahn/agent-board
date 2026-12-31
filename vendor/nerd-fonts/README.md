# Nerd Fonts symbols

The fallback font for Nerd Font symbols in the Control view's terminal: the lock, branch and
Powerline icons that status lines and prompts draw in the private use areas, which a phone or any
other device without a Nerd Font would show as blanks. It is vendored so that neither the page nor
its build fetches it from anywhere. `web/public/symbols.ttf` is a link to
`SymbolsNerdFontMono-Regular.ttf` and `web/public/symbols-licences.txt` one to `LICENSES.txt`: the
page build holds copies of them, which the server serves at `/symbols.ttf` and
`/symbols-licences.txt`; the page names the font in the terminal's font stack.

- Project: Nerd Fonts (https://github.com/ryanoasis/nerd-fonts)
- Version: `v3.5.1`
- Font: "Symbols Nerd Font Mono", the symbols-only font whose glyphs are all one cell wide, as the
  terminal grid needs
- Source: the release asset
  https://github.com/ryanoasis/nerd-fonts/releases/download/v3.5.1/NerdFontsSymbolsOnly.tar.xz
- Fetched with: `gh release download v3.5.1 -R ryanoasis/nerd-fonts -p NerdFontsSymbolsOnly.tar.xz`,
  then `tar -xJf NerdFontsSymbolsOnly.tar.xz SymbolsNerdFontMono-Regular.ttf LICENSE README.md`
- Licence: see "Licence" below; the project's own is MIT, in `LICENSE` beside this file

| File                              | Taken from the archive            | sha256                                                             |
| --------------------------------- | --------------------------------- | ------------------------------------------------------------------ |
| `SymbolsNerdFontMono-Regular.ttf` | `SymbolsNerdFontMono-Regular.ttf` | `fe471e538392f51910faab985fa8e192a39dd3426125edd15b71b3680df0e749` |
| `LICENSE`                         | `LICENSE`                         | `84a7a98c82140fb12c37fe42b93805baa16024cb3e5acc599b7ffe612c55d847` |

The archive `NerdFontsSymbolsOnly.tar.xz` has the sha256
`01172f37db8543edb102e5cb5c64101c9f4686630804d49b419aa07b23a69996`.

To check the files, run this in this directory:

```sh
sha256sum -c <<'EOT'
fe471e538392f51910faab985fa8e192a39dd3426125edd15b71b3680df0e749  SymbolsNerdFontMono-Regular.ttf
84a7a98c82140fb12c37fe42b93805baa16024cb3e5acc599b7ffe612c55d847  LICENSE
EOT
```

## The files are unmodified

The files are byte for byte the ones in the archive. Never edit or reformat them, and keep
formatters (`jj fix`) away from this directory. The font is not subset or converted.

## Updating

Fetch the symbols-only archive of the new release the same way, check the files against the
archive, replace both files together and update the version, command, checksums and the table of
glyph sets below from the archive's `README.md`. Bring `LICENSES.txt`, which is not in the
archive, up to date with that table from each set's own repository.

## Licence

The Nerd Fonts project and the patcher are MIT licensed (`LICENSE` beside this file). The font
bundles glyphs from the icon sets below, each under its own licence; `LICENSES.txt` beside
this file holds their texts. `cargo deny` checks crates only, so these are recorded by hand, from
the table in the archive's `README.md`.

| Icon set               | Upstream                                              | Version         | Licence     |
| ---------------------- | ----------------------------------------------------- | --------------- | ----------- |
| Codicons               | https://github.com/microsoft/vscode-codicons          | 0.0.45          | CC BY 4.0   |
| Devicons               | https://github.com/devicons/devicon                   | 2.17.0          | MIT         |
| extraglyphs            | https://github.com/source-foundry/Hack                | -               | MIT         |
| Font Awesome           | https://github.com/FortAwesome/Font-Awesome           | 6.5.1           | CC BY 4.0   |
| Font Awesome Extension | https://github.com/AndreLZGava/font-awesome-extension | 0.0.3           | MIT         |
| Font Logos             | https://github.com/lukas-w/font-logos                 | 1.3.0           | Unlicense   |
| Material Design Icons  | https://github.com/Templarian/MaterialDesign-Font     | Oct 6, 2022     | Apache 2.0  |
| Octicons               | https://github.com/primer/octicons                    | 18.3.0          | MIT         |
| Seti and original      | https://github.com/jesseweed/seti-ui                  | 0.8.1           | MIT         |
| Pomicons               | https://github.com/gabrielelana/pomicons              | 1.001           | OFL 1.1 RFN |
| Powerline Extra        | https://github.com/ryanoasis/powerline-extra-symbols  | 1.200           | MIT         |
| Powerline Symbols      | https://github.com/powerline/powerline                | 1.000 (ca 2013) | MIT         |
| Power Symbols IEC      | https://github.com/jloughry/Unicode                   | Feb 2015        | MIT         |
| Weather Icons          | https://github.com/erikflowers/weather-icons          | 2.0.10 (1.100)  | OFL 1.1     |

- Attribution, CC BY 4.0: the Font Awesome icons are by Fonticons, Inc. (https://fontawesome.com)
  and the Codicons by Microsoft (https://github.com/microsoft/vscode-codicons). Both are licensed
  under Creative Commons Attribution 4.0 International
  (https://creativecommons.org/licenses/by/4.0/); the glyphs are included in the font as
  distributed by Nerd Fonts, which may have adapted them to fit.
- Weather Icons (OFL 1.1) and Pomicons (OFL 1.1 with a Reserved Font Name) are under the SIL Open
  Font License 1.1 (https://openfontlicense.org). "Pomicons" is a Reserved Font Name: the glyphs
  are used here as the upstream font distributed by Nerd Fonts, and nothing in this repository
  uses that name for a modified font.
- Font Logos is released into the public domain under The Unlicense (https://unlicense.org).
