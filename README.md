# comparerr

A friendlier `git diff` for your terminal: a TUI with a navigable file list,
inline or side-by-side views, line numbers, and word-level change highlighting.

## Install / run

```sh
cargo build --release          # binary at target/release/comparerr
cargo run --                   # or run directly from the repo
```

## Usage

```sh
comparerr                          # unstaged changes (plain `git diff`)
comparerr --cached                 # staged changes
comparerr HEAD~3                   # everything in the last three commits
comparerr main..feature -- src/    # a branch range, limited to one path
comparerr -s -U10 HEAD~1           # side-by-side with 10 lines of context
comparerr -f old.rs new.rs         # compare any two files (git not needed)
```

Everything that isn't a comparerr flag is passed straight through to
`git diff`, so **all git diff options work**: revision ranges, `--cached`,
`--no-index`, `-U<n>`, `--diff-filter`, pathspecs after `--`, and so on.
Options that produce non-patch output (`--stat`, `--name-only`, ...) are
printed as-is. When stdout is piped, comparerr prints the raw diff instead
of opening the TUI, so it stays script-friendly.

### Flags

| Flag | Meaning |
|------|---------|
| `-i`, `--inline` | Unified view (default) |
| `-s`, `--side-by-side` | Two-column view |
| `-f`, `--files OLD NEW` | Diff two arbitrary files without git |

### Keys

| Key | Action |
|-----|--------|
| `↑` / `↓` (or Tab / Shift-Tab) | Select previous / next file |
| `j` / `k` | Scroll the diff one line |
| `Space` / `b`, PgDn / PgUp | Page down / up |
| `←` / `→` (or `h` / `l`), `0` | Pan long lines horizontally, reset |
| `g` / `G`, Home / End | Jump to top / bottom |
| `v` (or `s` / `i`) | Toggle side-by-side ↔ inline |
| `q`, Esc, Ctrl-C | Quit |
