# The theme format

A theme is one `theme.toml` of at most one mebibyte.
Put the `schema` key before the first table as `schema = 1`.
The [JSON Schema](../schema/theme-1.json) describes the keys and types.
The loader reports [E0501](../diagnostics.md#e0501) for malformed TOML.
It reports [E0502](../diagnostics.md#e0502) for an unsupported schema version, an unknown or missing key, or a value of the wrong type.
For example, `tab_width = 256` under `[code]` exceeds the range of an unsigned byte.
A value outside its grammar reports [E0503](../diagnostics.md#e0503) with its path, such as `masters.bullets.slots.body.region.x`.

Run `sivi theme check <directory>` to see the source line for each rejected setting.
The loader points to the key for an invalid name and to the value for an invalid setting.
If a slot omits a setting that its binding requires, the loader points to the slot name.
A quoted name such as `"body.text"` is one key, even when the path in the note resembles the `text` setting of slot `body`.
JSON diagnostics count lines and byte columns from one.
The range includes the last byte of the token.

## Inheriting colors

To change a color without copying a whole theme, [extend one bundled theme](../adr/themes-extend-one-parent-over-a-grid.md).
For example, save the following five lines as `theme.toml` to replace the accent in `plain`.

```toml
schema = 1
extends = "plain"

[colors]
accent = "#173e72"
```

Set `extends` before the first table to `plain`, `blank`, `editorial`, or `studio`.
A path or an unknown name triggers [E0514](../diagnostics.md#e0514).
A child theme accepts the optional `palette`, `colors`, `typography`, `text`, `tables`, `layout`, and `masters` tables alongside `schema` and `extends`.
The child inherits any settings it leaves out.
A [palette](#fonts-and-colors) in the child replaces the inherited colors for the roles it defines.
A color under `colors` in the child takes precedence over both the palette and the parent.

## Tracing a setting

Save the [accent example](#inheriting-colors) as `local/theme.toml` and run [`sivi theme show local`](cli.md#theme-settings).
The parent supplies the page width and the child supplies the accent.
Look for two lines in the output.

```text
page.width = "960pt"  "plain":8:9
colors.accent = "#173e72"  "local/theme.toml":5:10
```

The command shows the declarations that survive inheritance.
It omits `extends`, removed settings, and defaults with no declaration.
A default font appears once under `typography.font`.
A style that sets its own font keeps a separate entry.
Each generated color cites the palette seed or name.
An explicit color cites its own value.
Colors use lowercase hexadecimal digits.

The path of a nested setting uses dots.
Array indices start at zero, so `masters.title.decor[0].kind` names the first decoration's `kind`.
An array of values such as a font stack occupies one entry.

## A default font for text

A child can change the font of every inherited text style with one setting.
For example, use Montserrat for Latin text and Zen Kaku Gothic New for Japanese text in `editorial`.

```toml
schema = 1
extends = "editorial"

[typography]
font = ["Montserrat", "Zen Kaku Gothic New"]
```

In a child, the only setting that `typography` accepts is `font`.
Each text style keeps the size, weight, and line height of its parent unless you [override a property](#overriding-a-text-style).
Run `sivi theme check <directory>` to check the line heights.
The command reports [E0511](../diagnostics.md#e0511) if a font needs more space.
Inline marks and code blocks keep their own explicit fonts.

If the primary family lacks a face, [E0510](../diagnostics.md#e0510) points to the family.
If a fallback lacks the requested weight, [W0502](../diagnostics.md#w0502) points to its entry in the list.
If a child changes the font, the report points to the selected family and shows the weight, italic style, or line height that the font must support.
If only the weight or line height changes, the report points to the changed setting and shows the font in the parent.
For a standalone theme, the report points to the font in the style or to the default that supplies it.

In a standalone theme, `typography.font` supplies the default for every text style without a `font`.
A font under `text.<name>` overrides the default for that style.
If a style has neither a font nor a default, the loader reports [E0502](../diagnostics.md#e0502).

## Overriding a text style

To change the title size in `plain`, save the following five lines as `theme.toml`.

```toml
schema = 1
extends = "plain"

[text.title]
size = "34pt"
```

A child inherits each style by name.
Set any of `font`, `size`, `weight`, `color`, `line_height`, and `align` under `text.<name>`.
For example, set `align = "none"` under `[text.caption]` to remove the inherited alignment and use the default left alignment.
The loader looks for the font in the child style, then in the child's `typography.font`, then in the parent.

If the parent has no style of that name, set `size`, `weight`, `color`, and `line_height`.
Also supply `font` in the style or set `typography.font` in the child.
If a required setting is missing, [E0502](../diagnostics.md#e0502) points to the style name.

## Overriding a master or slot

To move the body of a blank slide, set only its region.
The slot keeps the text style and the list of accepted blocks from `plain`.

```toml
schema = 1
extends = "plain"

[masters.blank.slots.body]
region = { x = "124pt", y = "85pt", width = "686pt", height = "320pt" }
```

The loader matches masters and [slots](#slots) by name.
An inherited entry keeps its position.
The loader appends new entries in the order the child declares them.
A new slot needs `binds`, `region`, and `text`.
After all changes, a theme needs at least one master, and each master needs one to eight slots.
If a ninth slot remains, [E0110](../diagnostics.md#e0110) points to its name.

Provide all four measurements when you replace a `region`.
An `image` table replaces all the image settings for the slot.
For example, setting `image = { fit = "contain" }` removes an inherited shadow.
The `decor` array replaces the entire list of [decorations](#decor).

Use `"none"` to remove an inherited slot, master, decoration list, or optional slot field.
For example, the following child removes the `statement` master, the title slot in `bullets`, and the limit on list depth in its body.

```toml
schema = 1
extends = "plain"

[masters]
statement = "none"

[masters.bullets.slots]
title = "none"

[masters.bullets.slots.body]
max_depth = "none"
```

A section slot inherits its [heading style](#section-headings) even when the parent uses the default.
Each slot inherits a [block gap](#block-spacing) too.
Removing any other declaration that the parent lacks triggers [E0502](../diagnostics.md#e0502).
If two slots overlap after a change, the diagnostic can point to both the change and the inherited region.

## Units and names

A measure accepts a length in `pt` or a value in `em` relative to the font size.
Use at least one digit in the number and at most three after the decimal point.
For example, `.5em` and `1.pt` are valid, but `pt` and `.em` lack a digit.
Positions and extents accept lengths or percentages of the page side with a `%` suffix.
Use a decimal such as `1.45` for a ratio, `#rrggbb` for a color, and 100 to 900 for a weight.
A style name starts with a lowercase letter and continues with lowercase letters, digits, or underscores.
An identifier starts with a lowercase letter followed by up to 31 lowercase letters, digits, or dashes.
For `font`, give a Typst family name without style words, such as `Shippori Mincho`, or a nonempty list of names.
Typst tries the families in order when it needs a character.

## Tables

For a standalone theme, set `theme.name` to an identifier and give `page` a `width`, `height`, and a color name for `background`.
Define colors by name under `colors` or use a `palette`.
In `typography`, set `min_size`, `paragraph_gap`, and the `fallback` family list.
Each standalone style under `text.<name>` specifies `size`, `weight`, `color`, `line_height`, and optional `align`.
Set `font` to a family name or a nonempty list of names, or use the [default font](#a-default-font-for-text).
The `inline` table gives a mark for `emphasis`, `strong`, `code`, `link`, and `mark`.

Use `lists` for `bullets`, `ordered`, `indent`, and `gap`.
The `ordered` pattern needs at least one [counting symbol](https://github.com/typst/typst/blob/9dfd3a08500b7896045f907433cf7b4b02434fad/crates/typst-library/src/model/numbering.rs#L292-L313).
For example, `"1."`, `"a)"`, and `"（一）"` number the items.
A pattern such as `"?"` triggers [E0503](../diagnostics.md#e0503) when the theme loads, even if the slide has no list.
If none of the fonts in the theme can display the marker, the compiler reports [E0604](../diagnostics.md#e0604) during layout.

In `code`, set `font`, `size`, `line_height`, `background`, `padding`, `highlight`, `tab_width`, and optional `theme`.
Set `tab_width` to an integer from 1 to 16 for the number of spaces per tab.
For example, `tab_width = 17` triggers `E0503`.
The optional `theme` names a [bundled scheme](#code-colors).
Set `text`, `header_weight`, `rule`, and `padding` under [`tables`](#tables-and-quotations).
Set `bar`, `bar_width`, and `indent` under `quotes`.
The `fonts` array lists the `family`, `path`, and `sha256` of each font file beside the theme.
Each master under `masters` declares one to eight slots in a `slots` table.
The loader counts slots per master.
If a master exceeds the limit, [E0110](../diagnostics.md#e0110) points to the ninth slot even if the deck never uses the master.
Define slots in `masters.<name>.slots.<slot>` and decorations in the `masters.<name>.decor` array.

### Baselines and gaps

Multiply the font size by `line_height` to get the distance between successive baselines.
In every [line box](../adr/baseline-distance-across-font-families.md), the baseline sits 0.88 em from the top and 0.12 em from the bottom.
The rest of the distance is [leading](https://typst.app/docs/reference/model/par/#parameters-leading).

`typography.paragraph_gap` adds space to the leading between blocks.
A [slot gap](#block-spacing) takes precedence over the default for the slot.
`lists.gap` does the same between list items.
Both gaps use the text style of the slot.
The compiler rounds each sum to the nearest 0.001 pt, with ties up.

In `plain`, 24 pt text at `line_height = 1.45` has 10.8 pt of leading.
A paragraph gap of 0.15 em adds 3.6 pt, so two blocks sit 14.4 pt apart.
A list gap of 0.05 em adds 1.2 pt and puts the baselines of two one-line items 36 pt apart.
To preserve the spacing in an existing theme, subtract the leading from the previous gap.
Use the result only if every style sharing the gap needs the same nonnegative value in the chosen unit.
Otherwise, a single gap changes at least one distance.
For example, suppose the previous gap was 0.1 em and the leading is 0.45 em.
Even a gap of zero adds 0.35 em to the old spacing.

The pitch must cover one em and the full height of `ÉÅÇgj国` across the families of the style.
The check includes fallback families, the faces of nested marks, and the weight of a table header.
A solid inline background extends the check to both edges of the line box.
A face that reaches 0.2 em below the baseline needs at least 1.08 em to clear the next background.
The compiler takes the highest and lowest points across the faces before rounding.
For example, the regular faces of JetBrains Mono and Shippori Mincho together need a pitch of at least 1.251 em.
The top of `Å` in JetBrains Mono sits 0.994 em higher than the baseline and the bottom of `j` in Shippori Mincho sits 0.257 em lower.

### Letters near the edge of a slot

The compiler [compares each run of text with a sample](../adr/ink-crosses-both-sample-and-slot.md).
The sample uses `ÉÅÇgj国` at the same baseline, size, and weight in the same face.
Only letters available in the face contribute to the sample.

An accent or a descender can reach past the sample if the slot has room.
Ink that crosses both the sample and the slot on the same side triggers [E0401](../diagnostics.md#e0401) when it extends more than 0.010 pt past the slot.
A field in `decor` uses its own box and [E0404](../diagnostics.md#e0404).
The compiler reports the largest excess of a repeated field once per deck.

### Marks

A mark can set `style` to `italic` or `color` and `font` to a font list.
It can also set `color`, `weight`, `background`, `marker`, and `underline`.
`mark` styles `==text==`, and every theme names it.

A `marker` places a band of `color` behind the text.
Set `opacity` from 0 for clear to 1 for solid.
For `top`, choose `ascender`, `cap-height`, `x-height`, `baseline`, or `bounds`.
For `bottom`, choose `descender`, `baseline`, or `bounds`.
The `extent` adds space on each side and `radius` rounds the corners.
The band is solid, from the ascender to the descender, flush, and square unless a key says otherwise.
Typst paints each script run on its own, so keep `extent` and `radius` at zero to avoid seams between kanji and kana.

An inline `background` covers the [line box](#baselines-and-gaps).
For a `marker`, Typst uses the band's [vertical edges](https://typst.app/docs/reference/text/highlight/#parameters-top-edge).
Each bundled theme uses `bounds` for both edges so the band follows the printed letters.

For custom edges, check how the band fits between lines.
In JetBrains Mono at 48 pt, a band from the ascender to the descender measures 63.36 pt.
At a pitch of 57.6 pt, the next band can cover 5.76 pt of the first.

Use `underline = true` for a plain line in the text color.
For a custom line, give a table with `color`, `opacity`, `thickness`, `offset` below the baseline, `extent`, and `behind`.
The `behind` option draws the line behind the letters and across their descenders.
An `opacity` needs a `color` beside it, since the plain line takes the text color.

### Tables and quotations

Typst sizes table columns from the cell contents.
The top and bottom insets of each cell equal `padding`.
Set `gutter` in points for the horizontal gap between columns.
The default is twice `padding`.
The outer edges have no horizontal padding.
The only border is a line in the color `rule` under each row.
It crosses the gaps and stops at the last column, leaving any spare space to the right.
Set `rule_width` in points to change the thickness from 0.5 pt.
Use `rule_width = "0pt"` to omit the lines.

A child theme inherits each field it leaves out.
For example, the following theme brings the columns closer together and draws thicker rules.
The top and bottom insets stay at 6 pt.

```toml
schema = 1
extends = "plain"

[tables]
gutter = "3pt"
rule_width = "1pt"
```

Use `gutter = "none"` or `rule_width = "none"` in a child to restore the default.
The default gap follows the child's `padding` when the child changes it.

When text exceeds its cell width by more than 0.010 pt, [E0402](../diagnostics.md#e0402) identifies the row with the largest excess.

A quotation sets its text `indent` from the left edge of its region, and its `bar` fills the first `bar_width` of the region.

### Fonts and colors

Styles can use a bundled family, one of the theme's `fonts`, or a family from the catalog.
Use `sivi fonts list` to see the catalog and `sivi fonts install` to add a family to the library.

The `palette` table derives ten colors in the [OkLCh color space](https://www.w3.org/TR/css-color-4/#ok-lab).
The roles are `paper`, `ink`, `muted`, `rule`, `code_bg`, `accent`, `accent2`, `accent3`, `highlight`, and `soft`.
The `mode` of `light` or `dark` sets lightness and chroma.
On the generated `paper`, `ink` has a contrast ratio of at least 7:1.
Each of `accent`, `accent2`, and `accent3` has a contrast ratio of at least 4.5:1 on the same paper, so you can use any accent for body text.
Choose a `harmony` for up to three hue families from `mono`, `analogous`, `complementary`, `split`, or `triadic`.
A color named under `colors` wins over the role of the same name.
If you override the text or paper color, check the contrast of the pair with `sivi theme check <directory>`.
Give a `seed` color or a palette `name` from `ink`, `indigo`, `sakura`, `matcha`, `sunset`, `ocean`, `wine`, `sand`, `slate-night`, `neon-night`, `forest`, and `coral`.
Explicit `mode` and `harmony` settings override the named defaults.
For a seed, `mode` defaults to `light` and `harmony` to `complementary`.
`sivi palette` lists the named palettes and prints the colors from a seed or a name.

A hue family fits in a 30° arc on the color wheel, including both endpoints.
The count is the fewest such arcs that cover all colors with chroma of at least 0.04.
For example, 350° and 20° share one family across 0°.
The hues 0°, 30°, and 60° need two families in any order.
Renaming a color or repeating it under another name preserves the count.

Text contrast below 4.5:1 triggers `E0513`, more than three hue families trigger `W0503`, and paper chroma greater than 0.06 triggers `W0504`.
The compiler checks contrast on paper or, for a backdrop, on the scrim over mid gray.
The check assumes an image no lighter than mid gray and uses the slot edge nearest the clear end.
A backdrop without a scrim under a front slot triggers `W0505`.

### Code colors

Run `sivi code-themes` to list the bundled Base16 schemes and their variants.
Set `code.theme` to a slug such as `dracula` or `catppuccin-latte`.
The scheme replaces `code.background` and the text color with its own background and foreground.
Each token takes the color for its role.
A slug the binary lacks reports `E0512` with the nearest slug.

## Named areas

Use [the column grid](../adr/themes-extend-one-parent-over-a-grid.md) to share positions across masters.
In `[layout]`, set `margin_x` for both horizontal margins and `gutter` for the space between columns.
Both default to zero.
Use points or a percentage of the page width.
The margins leave the vertical position unchanged.
The grid defaults to twelve columns.

```toml
schema = 1
extends = "plain"

[layout]
margin_x = "60pt"
gutter = "30pt"
columns = 2

[layout.areas.panel]
columns = [1, 2]
y = "40pt"
height = "440pt"

[masters.blank.slots.body]
region = { area = "panel", columns = [2, 2] }
```

On a 960 pt page, each column in the example spans 405 pt.
The body starts 495 pt from the left edge.
Set `region = "panel"` to use the entire 840 pt area, including the gutter.

Number columns from one and include both ends of each span.
A slot can replace the span with any valid pair of column numbers on the same grid.
It keeps the area's `y` and `height` in points or percentages of the page height.
Each column needs at least one millipoint after margins and gutters.
When division leaves spare millipoints, the first columns each get one.

A child inherits the grid and can replace a named area as a unit.
Set `columns`, `margin_x`, or `gutter` to `"none"` in the child to restore the default.
Use `[layout.areas]` with `panel = "none"` to remove the area.
A slot that names an undefined area triggers [E0507](../diagnostics.md#e0507).

## Slots

Set `binds` to `title`, `subtitle`, `section`, or `flow`.
Only `binds = "section"` takes a `section` number, counting `##` headings from one.
For flow and section slots, `accepts` lists kinds from `paragraph`, `list`, `code`, `quote`, `image`, `table`, and `heading`.
The theme loader accepts `heading` in the list, but headings follow their own rules.
A `#` needs a title slot.
Each `##` labels the next section and leaves its block count at zero.
Set `required` to `true` for a slot that needs content.
A required section needs a block after its heading.
Use `text` for the slot's style name.
Give `region` a [named area](#named-areas) or a table with `x`, `y`, `width`, and `height`.
Choose `top`, `middle`, or `bottom` for `valign` and `left`, `center`, or `right` for `align`.
Set `max_blocks` to limit the total number of blocks in the slot.
A paragraph, a list of any length, and a table of any height together count as three blocks.
Set `max_depth` to limit the depth of each list.
A list without children has depth one.
Use an integer from 0 through 4294967295 for either limit.
A flow or section slot with `max_blocks = 0` takes no blocks.
A slot with `max_depth = 0` takes no lists.
Omit a limit to leave it unbounded.

Remove `max_items`, `max_rows`, `max_columns`, and `max_lines` from existing themes.
The compiler rejects unknown keys.
[Layout](../adr/fit-read-from-labelled-frames.md) checks the space that the content needs after wrapping.

For each flow block, the [binder](../adr/slot-binding-grammar.md) prefers the first slot whose `follows` names the previous block's slot.
If no follower exists or the follower refuses the block, the binder tries flow slots in declaration order.

### Block spacing

Use `gap` on a slot to change the space between blocks in that slot.
The default comes from `typography.paragraph_gap`.
A child can use `gap = "none"` on an inherited slot to restore the default.

In the following example, consecutive one-line paragraphs in the left column have a baseline distance of 40.8 pt.
The text size is 24 pt and the line height is 1.45 times the text size.
The compiler adds the 6 pt gap to the 34.8 pt line height.
The right column keeps the default gap of 0.15 em and a baseline distance of 38.4 pt.

```toml
schema = 1
extends = "plain"

[masters.comparison.slots.left]
gap = "6pt"
```

Use points or ems relative to the slot's text size.
The setting leaves the distance between lines of a paragraph and between list items unchanged.
A larger gap leaves less room for [pictures](#pictures-and-backdrops) between blocks.

### Section headings

Use `heading_style` on a section slot to choose the text style for its `##` heading.
A child of `plain` can use `caption` for the left heading alone.
The right heading keeps the style from `plain`.
The `text` setting still controls the body of each section.

```toml
schema = 1
extends = "plain"

[masters.comparison.slots.left]
heading_style = "caption"
```

By default, the heading uses `text.heading`.
If the theme lacks `text.heading`, the slot's `text` style applies to the heading too.
A child can set `heading_style = "none"` on an inherited section to restore the default.
The [settings report](#tracing-a-setting) omits the implicit value.

Only a section can use a heading style.
A title, subtitle, or flow slot with a heading style triggers [E0503](../diagnostics.md#e0503).
A reference to a style the theme lacks triggers [E0507](../diagnostics.md#e0507).

### Pictures and backdrops

Set `layer` to `front` for content or `back` for a backdrop.
A slot with `layer = "back"` requires `binds = "flow"`, `accepts = ["image"]`, and `max_blocks = 1`.
The compiler places it behind front slots without measuring it or checking for overlap.

The `image` table controls a picture alone in its slot.
`fit` is `contain` to show the whole image letterboxed in the box, or `cover` to fill the box and clip what reaches past it.
`radius` rounds the box's corners.
A `shadow` of `true` uses ink at 20% opacity with a soft edge and an offset of 6 pt right and down.
To customize the shadow, set `color`, `opacity`, and `offset`.
The compiler subtracts the offset from each dimension to keep the shadow within the slot.
Set `from` to `bottom` or `top` for a `scrim` that fades from its `color` and `opacity` to clear at the opposite edge.

When a slot holds two or more blocks, its pictures [share the height left by text](../adr/pictures-take-the-height-text-leaves.md).
The compiler measures the text and gaps with a one-em box per picture at the slot's text size.
Each picture gets an equal share of the spare height and uses `contain` to stay in view.
A wide image can occupy less than its share.

In the `plain` theme, the body of a `blank` slide measures 840 × 440 pt.
One 24 pt line and a 14.4 pt gap leave 401.6 pt for a picture.
With two pictures and two gaps, each picture gets 193.6 pt.

If the text, gaps, and reserved boxes exceed the slot by more than 0.010 pt, [E0401](../diagnostics.md#e0401) reports the excess.
The compiler counts complete blocks even when a picture takes only its reserved height.

## `decor`

Every decoration needs a `kind` and a `region`.
A `rect` entry also needs a `color`.
An `image` entry also needs a `path`.

A `page_number` entry needs a text style in `text`.
You can set `align` and `format`.
The format defaults to `{n}` and must include `{n}`.

A `field` entry needs a text style in `text` and a `field` of `title`, `author`, or `date`.
You can also set `align`.
For page numbers and fields, `align` overrides the style's alignment.

A key for another kind triggers [E0502](../diagnostics.md#e0502).
For example, remove `path` from a rectangle.
To draw the picture, add a separate `image` entry.

The PDF structure includes each `field` the first time it appears.
Later copies, page numbers, and decorative images and shapes are [artifacts](https://typst.app/docs/reference/pdf/artifact/).
Use an image slot for a picture that needs alternative text.

To place a byline after the slide content in the [reading order](https://typst.app/docs/guides/accessibility/), put its fields last in `decor` and below all front slots.
The compiler draws overlapping regions in their original order.

## What the loader refuses

An unknown built-in name in a deck triggers [E0514](../diagnostics.md#e0514).
A missing `theme.toml`, invalid UTF-8, or a file larger than the 32 MiB read limit triggers [E0515](../diagnostics.md#e0515).
If the operating system denies access, [E0702](../diagnostics.md#e0702) gives the reason.

After a successful read, a theme larger than one mebibyte triggers [E0110](../diagnostics.md#e0110).
Malformed TOML triggers `E0501`, a schema or key error triggers `E0502`, and a value outside the grammar triggers `E0503`.
A region outside the page triggers `E0504`, and overlapping front slots trigger `E0505`.
For a master with up to eight slots, the check reports every region with no area and every region outside the page.
It reports each overlapping pair of front slots whose regions have positive dimensions and fit on the page.
Two regions can share an edge.
Sizes below `typography.min_size` trigger `E0506`, and missing colors, styles, fonts, or named areas trigger `E0507`.

Two masters with identical slots and `decor` or two title slots in one master trigger `E0508`.
The same code covers gaps in section numbers, invalid backdrops, and `follows` cycles or references outside a master.
Missing masters or empty slot maps trigger `E0509` and missing faces trigger `E0510`.
A pitch shorter than one em or the sample height triggers [E0511](../diagnostics.md#e0511).
