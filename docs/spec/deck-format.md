# The deck format

Write the deck in a single UTF-8 file named `deck.md`.
A deck holds up to 1,000 slides and four mebibytes of text.
The deck supplies the content and the theme sets the appearance.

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

A line containing only `---` and optional trailing blanks forms a fence.
Three or more backticks or tildes after up to three spaces open a fenced code block.
Inside the block, `---` counts as content.
A `---` that follows a text line without a blank line reports `E0204`, since CommonMark would read a heading underline.
A deck whose first line is `---` opens its head there, and the head holds only `key: value` lines until its closing fence.
Slide front matter starts after the head's closing fence or a separator.
A fence closes the `key: value` lines.
A slide key without a closing fence triggers `E0102`.
The scanner replaces front matter with spaces of equal width so the parser reports positions in the original deck.

## Keys

The deck head sets the theme and metadata.
For `theme`, use `plain`, `blank`, `editorial`, `studio`, or a relative directory path with a slash.
An unknown name triggers [E0514](../diagnostics.md#e0514).
A directory without `theme.toml` triggers [E0515](../diagnostics.md#e0515).
Both errors point to the selected value.
A [command-line override](cli.md) replaces the deck's choice and leaves its range out of the error.

Set `title` and `author` to strings of 1 to 200 characters each.
Write `date` as `YYYY-MM-DD`.
Use `[a-z]{2,3}(-[A-Z]{2})?` for `lang`.
The primary tags `ja`, `zh`, and `ko` select East Asian layout.

Give each slide a `master` unless the head sets `default_master`.
Both keys take an identifier.
Start with a lowercase letter and add up to 31 lowercase letters, digits, or dashes.
A slide can also set `id` to a unique identifier for links such as `[text](#id)`.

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

### Headings and paragraphs

Place a `#` title first and choose a master with a title slot to avoid `E0307`.
Each `##` labels a section.
An extra section triggers `E0305`.
Headings with three or more hashes trigger `E0205`.
An `===` or `---` underline triggers `E0204`.
An empty heading or list item triggers `E0220`.

A soft break adds a space except between East Asian characters.
A hard break with a backslash or two trailing spaces triggers `E0214`.
The theme styles `*em*`, `**strong**`, `` `code` ``, `~~gone~~`, and `==mark==`.
Use the theme's `mark` style for `==mark==`.

A link such as `[text](dest)` accepts `https:`, `http:`, `mailto:`, or `#slide-id`.
An unsupported scheme triggers `E0210` and an unknown slide ID triggers `E0308`.
A reference like `[text][ref]` without a definition triggers `E0221`.

### Images

Place `![alt](path)` alone in a paragraph.
Use a relative path inside the deck directory, such as `figures/map.png`.
Inline images and paths outside the directory trigger `E0212`.
Include a base name and a lowercase `.png`, `.jpg`, `.jpeg`, or `.svg` extension to avoid [E0222](../diagnostics.md#e0222).
Missing alternative text triggers `W0105`.

### Lists, tables, and quotations

Start list items with `-` or `1.`.
Each item takes one paragraph and an optional nested list.
Other item content triggers `E0218` and nesting beyond the slot's limit triggers `E0306`.
Task list markers such as `- [ ]` trigger `E0207`.

In a GitHub Flavored Markdown table, match the header's cell count in each row to avoid `E0219`.
A block quote beginning with `>` needs one paragraph to avoid `E0213`.

### Code and notes

The first word of a code fence's info string names the language.
Use `notes` for speaker notes.
A second notes block triggers `E0215`.
A code line wider than its slot triggers `E0402`.
Indented code triggers `E0209`.

### Unsupported content

Footnotes trigger `E0206` and math triggers `E0208`.
HTML blocks trigger `E0201`, inline HTML triggers `E0202`, and comments trigger `E0203`.
Thematic breaks such as `***`, `___`, and `- - -` trigger `E0216`.

## Placing content in sections

The [master](theme-format.md#slots) sets the order and kinds of content a slide can hold.
In the plain theme, `comparison` has two sections.
Put the text of each column after its own `##` heading.
A paragraph before the first `##` heading earns [E0303](../diagnostics.md#e0303).
If the master requires a section, a heading alone still leaves it empty and earns [E0304](../diagnostics.md#e0304).
