# Nerd Fonts 2 symbols

Nerd Fonts 3 moved the Material Design icons to other code points, so its font (`../nerd-fonts/`)
has nothing at U+F534 to U+F8FF. Status lines and prompts written for Nerd Fonts 2 still draw icons
there, the padlocks U+F83D to U+F840 among them. This font has those 972 symbols and no others.
`web/public/symbols-v2.ttf` is a link to it and `web/public/symbols-v2-licences.txt` one to
`LICENSES.txt`: the page build holds a copy of both, and the page names the font after the first one
in the terminal's font stack.

- Project: Nerd Fonts (https://github.com/ryanoasis/nerd-fonts)
- Version: `v2.3.3`, the last release before 3.0.0
- Source: `Symbols-2048-em Nerd Font Complete Mono.ttf` in the release asset
  https://github.com/ryanoasis/nerd-fonts/releases/download/v2.3.3/NerdFontsSymbolsOnly.zip
- Licence: see "Licence" below

| File                                | What it is                                 | sha256                                                             |
| ----------------------------------- | ------------------------------------------ | ------------------------------------------------------------------ |
| `SymbolsNerdFontMono-F534-F8FF.ttf` | the subset, made as below                  | `f7de0b45461c924d66e22a8bfc84b26d04afc23e35eae0f235e8b730dda4a79c` |
| `LICENSES.txt`                      | the licence texts, under a heading of ours | `36f3c57a222a87ca10c3ebcfcb4e0abbb9f6650f14d53b0a793972f4d7ee8023` |

| Source                                        | sha256                                                             |
| --------------------------------------------- | ------------------------------------------------------------------ |
| `NerdFontsSymbolsOnly.zip`                    | `9cf0c800de86bc31f1115b0f4762ef8d80a749f6cfa4cf7413b01fc563cc3f6a` |
| `Symbols-2048-em Nerd Font Complete Mono.ttf` | `ddb05047e25552f978ab404932061b2ed9f9dd03a1893ad505358360dceb87d2` |

To check the files, run this in this directory:

```sh
sha256sum -c <<'EOT'
f7de0b45461c924d66e22a8bfc84b26d04afc23e35eae0f235e8b730dda4a79c  SymbolsNerdFontMono-F534-F8FF.ttf
36f3c57a222a87ca10c3ebcfcb4e0abbb9f6650f14d53b0a793972f4d7ee8023  LICENSES.txt
EOT
```

## How the font was made

With `hb-subset` of HarfBuzz 14.1.0, which gives the same bytes every time:

```sh
curl --location --remote-name --user-agent curl \
  https://github.com/ryanoasis/nerd-fonts/releases/download/v2.3.3/NerdFontsSymbolsOnly.zip
unzip NerdFontsSymbolsOnly.zip 'Symbols-2048-em Nerd Font Complete Mono.ttf'
hb-subset --unicodes=F534-F8FF --name-IDs='*' \
  --output-file=SymbolsNerdFontMono-F534-F8FF.ttf \
  'Symbols-2048-em Nerd Font Complete Mono.ttf'
```

Never edit or reformat the font or the licence texts, and keep formatters (`jj fix`) away from this
directory.

## Licence

The whole font of the release is not used, because one of its sets, Pomicons, is listed there as
CC BY-NC-ND 3.0. The range taken lies inside one set, which `cargo deny` does not check:

| Icon set              | Upstream                                                | Version | Licence     | Source of the licence                                                         |
| --------------------- | ------------------------------------------------------- | ------- | ----------- | ----------------------------------------------------------------------------- |
| Material Design Icons | https://github.com/Templarian/MaterialDesign-Webfont    | 2.1.19  | OFL 1.1 RFN | https://github.com/Templarian/MaterialDesign-Webfont/blob/v2.1.19/license.md  |
| Google's icons in it  | https://github.com/google/material-design-icons         | -       | Apache 2.0  | https://github.com/google/material-design-icons/blob/master/LICENSE           |
| Nerd Fonts' own work  | https://github.com/ryanoasis/nerd-fonts                 | 2.3.3   | MIT         | `LICENSE` in the archive                                                      |

- The licence table of Nerd Fonts 2.3.3 calls the first set Apache 2.0. The set's own licence is the
  one followed here.
- "Material Design Icons" is a Reserved Font Name: no modified font may have it as its name. This one
  keeps the name it has in the release, "Symbols Nerd Font Mono", and the page calls it "Symbols Nerd
  Font 2 Mono".
- The OFL asks that every copy of the font comes with its copyright notice and licence, so the server
  sends the licence texts beside the font, at `/symbols-v2-licences.txt`.
