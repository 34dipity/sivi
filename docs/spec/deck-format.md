# The deck format

A deck is one UTF-8 file, `deck.md`, of at most four mebibytes and at most one thousand slides.
It holds content only; every look comes from the theme.

## Grammar

```text
deck        = [headmatter] slide *( separator slide )
headmatter  = fence NL *kvline fence NL        ; only at the very start of the file
fence       = "---" *SP                        ; a whole line
separator   = fence NL                         ; outside a fenced code block
slide       = [frontmatter] *line
frontmatter = 1*kvline fence NL                ; right after the head or a separator
kvline      = key ":" 1*SP value *SP NL
key         = 1*( %x61-7A / "_" )
value       = 1*VCHAR *( 1*SP 1*VCHAR )
```

`NL` stands for a [CommonMark line ending](https://spec.commonmark.org/0.31.2/#line-ending).
sivi accepts LF, CR, and CRLF in the same deck.
CRLF counts as one line ending.
The last line needs no line ending.
Line and column numbers start at one.
JSON diagnostics count columns in bytes.
The terminal counts characters.

A line that is exactly `---` with optional trailing blanks is a fence.
A line with up to three leading spaces and three or more backticks or tildes opens a fenced code block, and a fence inside it is content.
A `---` that follows a text line without a blank line reports `E0204`, since CommonMark would read a heading underline.
A deck whose first line is `---` opens its head there, and the head holds only `key: value` lines until its closing fence.
A slide starts with front matter when `key: value` lines follow the head's fence or a separator and a fence closes them; lines that start with a slide key and never close report `E0102`.
Front matter lines are replaced by spaces of the same width before the slide is parsed, so every position the parser reports is a position of the deck.

## Keys

| Where | Key | Value |
| --- | --- | --- |
| head | `theme` | a built-in theme, `plain`, `blank`, `editorial`, or `studio`, or a relative path with a slash to a theme directory |
| head | `default_master` | an identifier: a lowercase letter, then up to thirty-one lowercase letters, digits, or dashes |
| head | `title`, `author` | one to two hundred characters |
| head | `date` | `YYYY-MM-DD` |
| head | `lang` | `[a-z]{2,3}(-[A-Z]{2})?`; `ja`, `zh`, and `ko` lay text out as East Asian |
| slide | `master` | an identifier; required unless the head sets `default_master` |
| slide | `id` | an identifier, unique in the deck, which `[text](#id)` links reach |

An unknown key or a key in the wrong place reports `E0104`, a value outside its grammar `E0105`, a repeated key `E0106`, and a repeated slide id `E0107`.

A bad value leaves the other fields available for checks.
For example, a slide with `id: p1` and `master: Xx` reports `E0105` at `Xx`.
Links to `#p1` still resolve to the slide.
If a later slide sets `id: p1`, [E0107](../diagnostics.md#e0107) marks the later `p1` and points back to the first `p1`.
When an allowed key occurs twice, only the first entry can supply a value.
If the first value is invalid, the field stays empty and the second entry reports `E0106`.

A slide uses the deck's `default_master` only when it omits `master`.
If the theme lacks the default and at least one slide uses it, sivi reports [E0302](../diagnostics.md#e0302) once at the default name.
For example, two slides that use `default_master: bank` in the `plain` theme share one error in the head.
A third slide that sets `master: bank` gets a separate error at `bank` on the slide.

Write the year with four digits, from `0000` through `9999`.
The day must exist in the [Gregorian calendar](https://www.rfc-editor.org/rfc/rfc3339.html#section-5.7).
Use February 29 only in a [leap year](https://www.rfc-editor.org/rfc/rfc3339.html#appendix-C).
A year ending in `00` qualifies if 400 divides it.
For all other years, four must divide the year.
For example, `2000-02-29` is valid, but `1900-02-29` reports `E0105`.
A theme can display the deck date on a slide.
[`SOURCE_DATE_EPOCH`](cli.md#environment) controls the PDF creation date.

## Content

| Markdown | Reading | Refusal |
| --- | --- | --- |
| `#` | the slide's title, as the first block only | `E0307` for a misplaced title or a missing title slot |
| `##` | labels the next section | `E0305` when the master has no more sections |
| `###` and deeper, `===` or `---` underlines, empty headings or items | refused | `E0205`, `E0204`, `E0220` |
| paragraph | inlines; a soft break is a space, or nothing between East Asian characters | |
| `*em*` `**strong**` `` `code` `` `~~gone~~` `==mark==` | inline marks the theme styles; `==mark==` takes the theme's `mark` | |
| `[text](dest)` | `https:`, `http:`, `mailto:`, or `#slide-id` | `E0210`, `E0308` for an unknown id |
| `[text][ref]` without a definition | refused | `E0221` |
| a backslash or two spaces at a line end | refused | `E0214` |
| `-` and `1.` lists | items of one paragraph and an optional nested list; nesting to the slot's depth | `E0218`, `E0306` |
| `- [ ]` | refused | `E0207` |
| `![alt](path)` | alone in its paragraph; a relative path beside the deck ending in `.png`, `.jpg`, `.jpeg`, or `.svg` | `E0212`; `W0105` without alt |
| fenced code | the first word of the info string names the language; `notes` makes speaker notes | `E0215` for a second notes block; `E0402` when a line is too wide |
| indented code | refused | `E0209` |
| GFM table | a header row and rows with as many cells | `E0219` |
| `>` | one paragraph | `E0213` |
| footnotes, math | refused | `E0206`, `E0208` |
| raw HTML, inline HTML, comments | refused | `E0201`, `E0202`, `E0203` |
| `***`, `___`, `- - -` | refused: not a separator | `E0216` |

## Placing content in sections

The [master](theme-format.md#slots) sets the order and kinds of content a slide can hold.
In the plain theme, `comparison` has two sections.
Put the text of each column after its own `##` heading.
A paragraph before the first `##` heading earns [E0303](../diagnostics.md#e0303).
If the master requires a section, a heading alone still leaves it empty and earns [E0304](../diagnostics.md#e0304).
