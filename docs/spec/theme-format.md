# The theme format

A theme is one `theme.toml` of at most one mebibyte, with `schema = 1`.
For an unknown key, the loader reports `E0502` and its position.
Every value outside its grammar reports `E0503` with its path, such as `masters.bullets.slots.body.region.x`.

## Units and names

A measure accepts a length in `pt` with up to three decimal places or a value in `em` relative to the font size.
Positions and extents accept lengths or percentages of the page side with a `%` suffix.
Use a decimal such as `1.45` for a ratio, `#rrggbb` for a color, and 100 to 900 for a weight.
A style name starts with a lowercase letter and continues with lowercase letters, digits, or underscores.
An identifier starts with a lowercase letter followed by up to 31 lowercase letters, digits, or dashes.
A font list gives one Typst family name without style words, such as `Shippori Mincho`, or a list that Typst searches in order for each character.

## Tables

Set `theme.name` to an identifier and give `page` a `width`, `height`, and a color name for `background`.
Define colors by name under `colors` or use a `palette`.
In `typography`, set `min_size`, `paragraph_gap`, and the `fallback` family list.
Each `text.<name>` sets `font` to a font list and specifies `size`, `weight`, `color`, `line_height`, and optional `align`.
The `inline` table gives a mark for `emphasis`, `strong`, `code`, `link`, and `mark`.
Use `lists` for `bullets`, `ordered`, `indent`, and `gap`.
In `code`, set `font`, `size`, `line_height`, `background`, `padding`, `highlight`, `tab_width`, and optional `theme`.
Use `tables` for `text`, `header_weight`, `rule`, and `padding`, and `quotes` for `bar`, `bar_width`, and `indent`.
The `fonts` array lists the `family`, `path`, and `sha256` of each font file beside the theme.
Define slots in `masters.<name>.slots.<slot>` and decorations in the `masters.<name>.decor` array.

A mark sets any of `style`, which is `italic` or `color`, `color`, `weight`, `font`, a font list, `background`, `marker`, and `underline`.
`mark` styles `==text==`, and every theme names it.

A `marker` is a translucent band behind the text: `color`, `opacity` from 0 for clear to 1 for solid, `top` among `ascender`, `cap-height`, `x-height`, `baseline`, and `bounds`, `bottom` among `descender`, `baseline`, and `bounds`, `extent` past the text on each side, and `radius`.
The band is solid, from the ascender to the descender, flush, and square unless a key says otherwise.
Typst paints each script run on its own, so keep `extent` and `radius` at zero to avoid seams between kanji and kana.

An `underline` is `true` for the plain line in the text color, or a table of `color`, `opacity`, `thickness`, `offset` below the baseline, `extent`, and `behind`, which lays the line behind the glyphs and across their descenders.
An `opacity` needs a `color` beside it, since the plain line takes the text color.

Typst sizes table columns from the cell contents.
The top and bottom insets of each cell equal `padding`.
The gap between columns is twice `padding`.
The outer edges have no horizontal padding.
The only border is a line in the color `rule` under each row.
It crosses the gaps and stops at the last column, leaving any spare space to the right.

When text exceeds its cell width by more than 0.010 pt, [E0402](../diagnostics.md#e0402) identifies the row with the largest excess.

A quotation sets its text `indent` from the left edge of its region, and its `bar` fills the first `bar_width` of the region.

A style sets text in a bundled family, a family of the theme's own `fonts`, or a family of the font catalog, which `sivi fonts list` shows and `sivi fonts install` places in the library.

A `palette` uses `oklch` to derive `paper`, `ink`, `muted`, `rule`, `code_bg`, `accent`, `accent2`, `accent3`, `highlight`, and `soft`.
The `mode` of `light` or `dark` sets lightness and chroma, targeting 7:1 contrast for ink and 3:1 for accents on paper.
Choose a `harmony` for up to three hue families from `mono`, `analogous`, `complementary`, `split`, or `triadic`.
A color named under `colors` wins over the role of the same name.
Give a `seed` color or a palette `name` from `ink`, `indigo`, `sakura`, `matcha`, `sunset`, `ocean`, `wine`, `sand`, `slate-night`, `neon-night`, `forest`, and `coral`.
Explicit `mode` and `harmony` settings override the named defaults.
Without a name, the mode is `light` and the harmony `complementary`.
`sivi palette` lists the named palettes and prints the colors from a seed or a name.

Text contrast below 4.5:1 triggers `E0513`, more than three hue families trigger `W0503`, and paper chroma greater than 0.06 triggers `W0504`.
The compiler checks text over paper or, for a backdrop, over a scrim on mid gray at the slot edge nearest the clear end.
A backdrop without a scrim under a front slot triggers `W0505`.

`code.theme` names one of the base16 schemes the binary carries by its slug, such as `dracula` or `catppuccin-latte`, which `sivi code-themes` lists with their variants.
With a scheme, the scheme's background and foreground replace `code.background` and the color of the code's text style, and every token takes the scheme's color for its role.
A slug the binary lacks reports `E0512` with the nearest slug.

## Slots

Set `binds` to `title`, `subtitle`, `section`, or `flow`, adding `section` only for `binds = "section"` to number the `##` heading from one.
For flow and section slots, `accepts` lists kinds from `paragraph`, `list`, `code`, `quote`, `image`, `table`, and `heading`.
Use `required` to demand content and `follows` to name the slot that must immediately precede it.
Set `x`, `y`, `width`, and `height` in `region` and a style name in `text`.
Choose `top`, `middle`, or `bottom` for `valign` and `left`, `center`, or `right` for `align`.
Use whole numbers for `max_blocks`, `max_items`, `max_depth`, `max_rows`, `max_columns`, and `max_lines`.

Slots keep their declaration order, which the binder reads when more than one slot accepts a block.

Set `layer` to `front` for content or `back` for a backdrop with `binds = "flow"`, `accepts = ["image"]`, and `max_blocks = 1`.
The compiler places it behind front slots without measuring it or checking for overlap.

The `image` table controls a picture alone in its slot.
`fit` is `contain` to show the whole image letterboxed in the box, or `cover` to fill the box and clip what reaches past it.
`radius` rounds the box's corners.
A `shadow` of `true` uses ink at 20% opacity with a soft edge and an offset of 6 pt right and down.
To customize it, set `color`, `opacity`, and `offset`, which the compiler subtracts from the box dimensions.
Set `from` to `bottom` or `top` for a `scrim` that fades from its `color` and `opacity` to clear at the opposite edge.

## `decor`

Each entry has a `kind` and `region`, with `color` for `rect` or `path` for `image`.
Use `text` and `align` for `page_number` with `{n}` in `format`, or for `field` with a `field` of `title`, `author`, or `date`.

The `align` of a `page_number` or a `field` replaces the `align` of its text style.

The PDF structure includes each `field` the first time it appears.
Later copies, page numbers, and decorative images and shapes are [artifacts](https://typst.app/docs/reference/pdf/artifact/).
Use an image slot for a picture that needs alternative text.

To place a byline after the slide content in the [reading order](https://typst.app/docs/guides/accessibility/), put its fields last in `decor` and below all front slots.
The compiler draws overlapping regions in their original order.

## What the loader refuses

Malformed TOML triggers `E0501`, schema or key errors trigger `E0502`, and values outside the grammar trigger `E0503`.
A region outside the page triggers `E0504`, overlapping front slots trigger `E0505`, sizes below `typography.min_size` trigger `E0506`, and missing colors, styles, or fonts trigger `E0507`.
Masters with identical slots and `decor`, section gaps, invalid backdrops, two title slots, or `follows` cycles or references outside a master trigger `E0508`.
Missing masters or empty slot maps trigger `E0509`, missing faces trigger `E0510`, and line heights below the natural line box trigger `E0511`.
