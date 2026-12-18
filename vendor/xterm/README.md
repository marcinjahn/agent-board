# xterm.js

The browser terminal emulator of the board's Control view, vendored so the board needs no network
and no build step. The server embeds `xterm.js` and `xterm.css` in the binary and serves them at
`/xterm.js` and `/xterm.css`.

- Package: `@xterm/xterm`
- Version: `6.1.0-beta.340`
- Fetched with: `npm pack @xterm/xterm@6.1.0-beta.340`
- Licence: MIT, in `LICENSE` beside this file

| File        | Taken from the package  | sha256                                                             |
| ----------- | ----------------------- | ------------------------------------------------------------------ |
| `xterm.js`  | `package/lib/xterm.js`  | `be452111f963ec0995d7363ddb4f90dddf9cf1ac23a1ee8c1a8080a1acb84c58` |
| `xterm.css` | `package/css/xterm.css` | `4d9a1d50808997f097ccc6040a5da6f6cb06b14e5ee2402df5196a218bba838f` |
| `LICENSE`   | `package/LICENSE`       | as in the package                                                  |

The tarball `xterm-xterm-6.1.0-beta.340.tgz` has the sha256
`e164b2d2da739ca1b2d16bb62c09e41be967008acecefc071d3d06a211c20184`.

To check the files, run this in this directory:

```sh
sha256sum -c <<'EOF'
be452111f963ec0995d7363ddb4f90dddf9cf1ac23a1ee8c1a8080a1acb84c58  xterm.js
4d9a1d50808997f097ccc6040a5da6f6cb06b14e5ee2402df5196a218bba838f  xterm.css
EOF
```

## The files are unmodified

The files are byte for byte the ones in the package. Never edit or reformat them, and keep formatters
(Prettier, `jj fix`) away from this directory.

## Updating

Use the latest 6.1 stable release if there is one, otherwise a pinned 6.1 pre-release. A new version
must have both working touch scrolling and the kitty keyboard protocol, and the late-join picture
(a terminal that joins a running session) has to be checked in it again. Replace all files together
and update the version, command and checksums above.

## Options the page sets

The kitty keyboard protocol is off by default in this version. The page switches it on with
`vtExtensions: { kittyKeyboard: true }`. Synchronized output (`CSI ? 2026`) needs no option.
