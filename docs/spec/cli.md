# The command line

`sivi` compiles one Markdown deck into a PDF.
When a check fails, the [catalog](../diagnostics.md) explains each code.

## Commands

```text
sivi build <DECK> [-o <OUT.pdf> | -o -] [--theme <NAME|DIR>] [--format human|json] [--deny-warnings] [--color auto|always|never]
sivi check <DECK> [--theme <NAME|DIR>] [--format human|json] [--deny-warnings] [--color auto|always|never]
sivi explain <CODE>
sivi theme check <NAME|DIR> [--format human|json] [--deny-warnings] [--color auto|always|never]
sivi theme show <NAME|DIR> [--format human|json] [--deny-warnings] [--color auto|always|never]
sivi theme list [--format human|json]
sivi ui [<DECK>]
sivi fonts list [--script <SCRIPT>] [--installed] [--format human|json]
sivi fonts install <FAMILY>... [--format human|json] [--color auto|always|never]
sivi fonts dir
sivi code-themes [--variant dark|light] [--format human|json] [--color auto|always|never]
sivi palette [<SEED|NAME>] [--mode light|dark] [--harmony mono|analogous|complementary|split|triadic] [--format human|json] [--color auto|always|never]
```

`build` selects a theme, lays out the slides with Typst, and checks the result before writing a PDF.
By default it replaces the deck's `.md` extension with `.pdf`.
Choose another path with `-o` or send the PDF to standard output with `-o -`.
`check` performs the same layout checks without writing a PDF.

Use `sivi explain E0401` to look up a diagnostic in the [catalog](../diagnostics.md) without opening a deck.
Enter the uppercase code, including any leading zeros.
The command writes the severity, code, and meaning to standard output and exits with status `0`, even for an error code.
A missing, unknown, or retired code gives status `2` with a message on standard error and no standard output.

`theme check` accepts a built-in name or a directory with `theme.toml` and its assets.
`theme show` checks the same input and prints the [effective settings](theme-format.md#tracing-a-setting) with their sources.
`theme list` describes the [built-in themes](../themes.md) and lists the masters of each.
`--theme` overrides the deck's `theme:` setting for a build or check.

`ui` opens the [terminal interface](../ui.md) for the specified deck.
Without a path it looks for exactly one `.md` file in the working directory.
Use the interface to preview slides, inspect diagnostics, watch for changes, or select themes, fonts, and palettes.

`fonts list` shows which fonts sivi bundles, which fonts the library contains, and which fonts you can install.
`fonts install` fetches the selected families from the pinned commit of google/fonts and checks each digest before installation.
`fonts dir` prints the library path.

`code-themes` lists the Base16 schemes available in `[code]`, with their identifiers, variants, names, and credits.
`palette` prints the ten colors of a seed or named palette as the `[palette]` and `[colors]` tables of a theme.
Omit the seed to list the available palettes.
Both commands can show swatches in terminals that support color.

## Theme settings

Run `sivi theme show plain` to see one setting per line on standard output.
Each line gives the path, value, file, line number, and byte column.
Values and filenames use JSON notation.
A built-in theme uses its name as the filename.

With `--format json`, the command writes one document in version `1` of the `sivi.theme` format.
The `settings` array preserves the order of masters, slots, and decorations.
Each entry gives the `path`, `value`, `file`, `start`, and `end`.
Each position counts `line` and byte `column` from one.
The range includes the last byte of the value.
The `diagnostics` array contains the same entries as `theme check`.

If validation fails or `--deny-warnings` rejects a warning, human output omits the settings and JSON reports an empty `settings` array.

## Streams

`-o -` and `--format json` both require standard output.
Choose one per command.
For human output, sivi writes each diagnostic and the lines from its source to standard error.
Each span names the deck, the selected theme or a built-in parent theme.
Both the terminal and JSON show diagnostics in [source order](../adr/spans-identify-their-source.md).
Deck locations come first, then the selected theme and its parents.
Within each source the primary span sets the order by line and byte column.
Ties keep their original order.
Diagnostics without a primary span come last in their original order.
`--color auto` enables styling when standard error is a terminal and `NO_COLOR` is empty or unset.

## Exit status

Use the [exit status](../adr/exit-status-names-who-acts.md) to choose a remedy for `build`, `check`, `theme check`, or `theme show`.

Status `0` means the command succeeded.
Status `1` means the deck or theme needs a change.
Examples include a deck over 32 MiB or a warning under `--deny-warnings`.

Status `2` means the command needs a change.
Check the arguments and the deck path.
Status `3` identifies a compiler defect, such as a layout that fails to converge.
Status `4` means the operating system blocked a read or refused to save the PDF.
Check file permissions, directory paths, and free space.

A compiler defect takes priority over an environment error.
An environment error takes priority over a content error.
A missing deck ends the build before any content checks.
Use `--format json` to read the path and reason even if sivi fails to open the deck.
A missing deck gives `E0111`.
An operating system read failure gives `E0112` for a deck, `E0702` for a theme file, or `E0703` for an image or a font.
A missing image, a missing font, or a file that exceeds the byte limit still gives status `1`.
A failed PDF write gives `E0701`.

## Environment

Set `SIVI_HOME` to choose the data directory.
The font library lives in its `fonts` subdirectory.
Without `SIVI_HOME`, Windows uses `%LOCALAPPDATA%\sivi`.
Other systems use `$XDG_DATA_HOME/sivi`, falling back to `$HOME/.local/share/sivi`.
Empty values count as unset.

The [build timestamp](https://reproducible-builds.org/specs/source-date-epoch/) counts whole seconds from `1970-01-01T00:00:00Z`.
Use a value from `0` through `253402300799`, the last second of `9999` in UTC.
An invalid value stops `build`, `check`, or `ui` with exit status `2`.
The [date on a slide](deck-format.md#keys) comes from the deck.

Without `SOURCE_DATE_EPOCH`, sivi omits the PDF creation date.
Only `fonts install` uses the network.
The PDF bytes depend on the deck, the theme and its files, the images, the bundled and installed fonts, `SOURCE_DATE_EPOCH`, and the sivi version alone.

## The JSON document

For builds and checks, `--format json` writes one document, described by [`docs/schema/diagnostics-1.json`](../schema/diagnostics-1.json).

Run `sivi check --format json fixtures/decks/fail-overflow-body/deck.md` from the repository root to reproduce the example.

```json
{
  "format": "sivi.diagnostics",
  "version": 1,
  "deck": "fixtures/decks/fail-overflow-body/deck.md",
  "diagnostics": [
    {
      "code": "E0401",
      "severity": "error",
      "message": "content bound to slot `body` is 508.8pt taller than its region",
      "slide": { "number": 1, "id": null, "master": "bullets" },
      "spans": [
        { "file": "fixtures/decks/fail-overflow-body/deck.md", "start": { "line": 9, "column": 1 }, "end": { "line": 16, "column": 135 }, "text": "content bound to `body` starts here", "primary": true }
      ],
      "notes": ["region 840pt × 324pt at (60pt, 156pt); content needs 832.8pt", "3 of 8 list items fit", "sivi never shrinks or splits content; see docs/diagnostics.md#e0401"],
      "helps": ["shorten the first block, which alone overflows the region", "shorten the content or split the slide"],
      "doc": "docs/diagnostics.md#e0401"
    }
  ],
  "output": null
}
```

`output` holds the published path, the page count, and the SHA-256 of the PDF after a successful build.
A check reports the page count alone.
Human and JSON diagnostics show lengths in points with up to three decimal places.
Both forms show `12pt`, `-0.01pt`, and `0.001pt` without rounding.
Columns count bytes from one, as the human rendering does.
