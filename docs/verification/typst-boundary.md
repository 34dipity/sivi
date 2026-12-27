# The Typst boundary

Typst lays out the slides, so its behavior is an external semantic boundary of sivi.
No proof covers it.
Instead, every assumption sivi makes about Typst is written down here and re-checked by a test in `crates/sivi-typst/tests/boundary.rs` on every run, against the pinned `typst 0.15.1`.
A Typst upgrade that breaks an assumption fails that test before it can change a verdict.

| Assumption | Test |
| --- | --- |
| A string literal preserves the original text when Typst reads it as metadata | `typst_recovers_the_original_text_from_each_string_literal` |
| Typst receives theme faces in file order after the bundled fonts and skips empty files | `theme_files_add_faces_in_order_after_the_bundled_fonts` |
| `measure(width: W, body)` inside a placed block returns the height the content needs at width W, and measuring each prefix of the parts gives cumulative heights that never decrease and end at the full height | `measure_at_the_region_width_reports_the_required_height_and_rising_prefixes` |
| Japanese text without spaces wraps at the region width, and the bundled fonts show every character of it | `japanese_text_wraps_at_the_region_width_without_spaces` |
| Content placed with `place` never adds a page, however far it overflows; the overflow shows only as items whose boxes lie below the page | `a_placed_region_that_overflows_the_page_never_adds_a_page` |
| A `metadata` marker's location reports the page it landed on, and consecutive slides separated by `pagebreak()` land on consecutive pages | `each_slide_marker_lands_on_its_own_page` |
| Walking the frames with the group transforms accumulated puts every text box of a placed region inside that region when the text edges are `bounds` | `text_leaves_land_inside_the_region_that_placed_them` |
| A code line that cannot break keeps its natural width and its text box leaves the region to the right, which `measure` does not report because it clamps the width | `an_unbreakable_code_line_leaves_the_region_to_the_right` |
| A character no bundled font covers is shaped with glyph 0, which the frame walk reports as a missing glyph | `a_character_no_bundled_font_has_is_reported_as_a_missing_glyph` |
| A font family outside the bundle compiles with an `unknown font family` warning, which the adapter surfaces instead of hiding | `a_family_outside_the_bundle_is_a_warning_the_adapter_surfaces` |
| A marker the emitter promised but the document lacks, or holds twice, is an error and never a verdict | `a_missing_marker_is_an_error_and_never_a_verdict` |
| The label of a block stays on the group of its frame, and nested blocks give nested groups, so an item belongs to the innermost labelled box around it | `an_item_belongs_to_the_innermost_labelled_box_around_it` |
| Each box label must occur once in the document and once in the emitter protocol | `every_labelled_box_needs_one_matching_entry_in_the_emitter_protocol` |
| A clip limits glyph ink and preserves the text advance and labelled frame | `a_clip_limits_glyph_ink_but_preserves_the_advance_and_the_labelled_frame` |
| The baseline can cross either edge of a frame while the frame keeps its height | `a_text_baseline_can_fall_outside_its_labelled_frame` |
| A label around the text of a list item or quotation preserves the position of every item | `a_label_around_the_text_of_an_item_or_of_a_quotation_moves_nothing` |
| The frame inside a list or quotation gives the available width for all three alignments in both text directions | `a_word_wider_than_a_column_passes_the_frame_of_its_label_by_its_whole_excess` |
| Typst cuts the frame of a block to a finite area around it, so a box keeps its whole height only in an area with room for it | `a_labelled_block_keeps_its_whole_height_only_where_the_area_around_it_has_room` |
| A word wider than its block passes the right side when it aligns left, the left side when it aligns right, and both sides when it aligns center | `a_word_wider_than_its_block_passes_the_sides_that_its_alignment_leaves_free` |
| The advances of a wrapped line leave out the space at its end, a shape reads back without its stroke, and a mark passes its line by its `extent` | `a_line_counts_from_its_pen_to_its_last_advance_and_a_shape_without_its_stroke` |
| Two exports of the same document with the same identity and timestamp are byte-identical, and the timestamp is the only date in the PDF | `the_pdf_bytes_depend_on_the_inputs_alone` |
| A `raw` element sets its own font, which no bundled file provides, so only a `show raw: set text(font: ...)` rule gives it a bundled font; with `fallback: false` a plain `set text(font: ...)` leaves it without glyphs | `raw_takes_its_font_only_from_a_show_set_rule` |
| A `heading` element adds its own block spacing and text size, which `show heading: set ...` rules remove, so a title measures as its lines alone | `a_heading_under_show_set_rules_measures_as_its_lines` |
| A variable font sets the weight the text asks for along its axis, so one file serves every weight a theme sets | `a_variable_font_sets_the_weight_the_text_asks_for` |
| A font list falls through per glyph to the first family that has the glyph, with `fallback: false` keeping the host's fonts out | `a_font_stack_falls_through_to_the_family_that_has_the_glyph` |
| A `highlight` fill and an `underline` stroke with an alpha reach the frame as solid paints with that alpha, and as background decorations they come before the text they decorate | `a_translucent_decoration_keeps_its_alpha_and_lies_behind_the_text` |
| Every carried base16 scheme, written as the core's `tmTheme`, loads through `raw(theme:)` from the world and paints a keyword and a function name with the scheme's keyword and function colors; a token whose color equals the scheme's foreground takes the surrounding fill, which the emitter sets to that foreground | `every_carried_scheme_loads_as_a_raw_theme_and_paints_a_keyword_with_its_keyword_color` |
| For layout, the walker counts only the visible part of a vector image that extends beyond its clip | `a_covering_image_reaches_past_its_box_as_an_item_and_reads_back_as_the_box_it_shows_through` |
| For resolution, a 10 × 5 pixel image prints at 144 pixels per inch in a 5 pt window with `contain` and at 72 pixels per inch when `cover` doubles its width | `a_crop_keeps_the_printed_scale_of_an_image_inside_the_same_window` |
| A `rect` filled with `gradient.linear` reaches the frame as a shape with a gradient paint, and inside a clipped block its box reads back as the block | `a_gradient_fill_reaches_the_frame_as_a_gradient_paint_inside_its_clip` |
| The fill and the outline of a shape and the fill of a text run reach the frame as paints, so each item reads back with its colors in sRGB and their opacity | `a_leaf_carries_the_paint_that_fills_it_and_the_paint_of_its_edge` |
| A `tiling` reaches the frame as a repeated pattern, which the core can't describe, so the read-back stops with an error | `an_item_painted_with_a_repeated_pattern_is_an_error_and_never_a_leaf_without_paint` |
| A period at the end of a right-aligned line passes the edge of its block, and `overhang: false` keeps it inside | `a_period_at_the_end_of_a_right_aligned_line_stays_inside_the_block_without_overhang` |
| A line on one side of a block lies half outside it, and a negative `outset` of half its width moves it inside | `the_line_beside_a_block_is_centered_on_its_edge_until_an_outset_moves_it_inside` |
| A `table` stroke that names one side keeps the default black line on the others, and `rest: none` removes it | `a_table_stroke_that_names_one_side_keeps_the_default_line_on_the_others` |
| A labelled frame moves by the requested share of spare height and stays at the top when the content is taller than its slot | `a_labelled_frame_starts_at_the_measured_vertical_offset` |
| Empty cells keep their frame labels and each row rule spans the data columns and gutters | `a_table_labels_its_cells_and_rules_only_the_data_columns` |

## What the adapter trusts and what it checks

The adapter trusts Typst's line breaking, shaping, and `measure` function.
It returns a `ReadBackError` for a missing or duplicate marker, a box without a matching label, or a value of the wrong type.
It also rejects decreasing cumulative heights, lengths with an `em` component, and lengths beyond the core's range.

The [core](../../crates/sivi-core/src/report.rs) matches each measurement to its slide and region.
The core reports `E0902` for each requested region with no measurement or more than one measurement.
The check applies even when the record count matches the request.
The core reports `E0001` once for each unexpected combination of slide and region, including repeated entries.
A misplaced frame produces `E0903` and names the expected vertical position.

The available height minus the measured height gives the spare height, with a minimum of zero.
Top, middle, and bottom alignment leave none, half, and all of the spare height before the content.
The core rounds a half millipoint down when it computes the offset.
The adapter rounds the coordinates of each edge, so the resulting heights can differ by one millipoint.
The comparison uses the [ten-millipoint tolerance](../adr/fixed-point-lengths-in-millipoints.md).

The adapter reads the baseline from the pen position and the [width of the text run](https://docs.rs/typst/0.15.1/typst/text/struct.TextItem.html#method.width).
Accents and descenders change the [glyph bounds](https://docs.rs/typst/0.15.1/typst/text/struct.TextItem.html#method.bbox) without moving the baseline.
The core reports `E0903` if the baseline passes the top or bottom of its innermost labelled frame by more than the tolerance.
Runs on one baseline in the same frame share one diagnostic.

`World::today` returns `None`, so a theme that asks for the date fails to compile.
The font book holds only the bundled fonts and the theme's font files.

## Known limits of the pinned Typst

Typst uses ICU4X to break lines according to Unicode Standard Annex #14.
It lacks the tables in `JIS X 4051` and support for hanging punctuation.
In Typst 0.15.1, a newline between two CJK characters in markup becomes a space, so the emitter joins soft breaks itself.

`measure` limits the width to the region when the emitter supplies a width.
The report checks the items in each frame.

## Raster images

Typst [fits the image](https://typst.app/docs/reference/visualize/image/#parameters-fit) before clipping it to the requested area.
For each raster [frame item](https://docs.rs/typst-library/0.15.1/typst_library/layout/enum.FrameItem.html#variant.Image), the walker reads the decoded pixel dimensions and the printed width before clipping.
The walker rounds the full width to the nearest millipoint.
The layout checks still use the visible rectangle.

The [report](../../crates/sivi-core/src/report.rs) computes the number of whole pixels per inch at each placement.
[W0103](../diagnostics.md#w0103) names the slide and master for placements below 144 pixels per inch.
For images in the deck, the warning points to the source line of each use.
The loader can still read the file once.

## Table cells

The emitter wraps the [table](https://typst.app/docs/reference/model/table/) in a [grid](https://typst.app/docs/reference/layout/grid/).
The grid gives the table an automatic width and assigns the remaining space to an empty track.
Putting the empty track inside the table would add an extra cell to each row in the PDF structure.

Each cell has a labelled block with no explicit width.
The block can shrink to its column while the text inside retains its full advance.
The report compares the text advance with the block width and uses the row index to locate the source.
The header has index zero.

The [deck tests](../../crates/sivi/tests/decks.rs) count header and data cells in the PDF.
They check the reported width in all three alignments and the row with the largest overflow.

## List items

The [Markdown reader](../../crates/sivi-markdown/src/convert.rs) keeps the source range from the marker through the end of the paragraph.
The range excludes any nested list.

Each item has a label on the frame around its paragraph.
A parent item uses an inline [box](https://typst.app/docs/reference/layout/box/) before the child list.
A separate block would remove the gap before a [tight list](https://typst.app/docs/reference/model/list/#parameters-tight).
The test `the_parent_paragraph_stops_before_the_nested_list` checks the heights and positions of a paragraph on two lines, two child items, and a sibling.

[E0402](../diagnostics.md#e0402) points to the item with the largest excess width.
If two items exceed their available widths by the same amount, the report names the first in source order.
The test `a_wide_list_paragraph_points_only_to_its_item` exercises both cases.

## Code lines
The emitter puts each [`raw.line`](https://typst.app/docs/reference/text/raw/#definitions-line) in a box and labels it by its position in the fenced block.
It gives the block room beyond the slot so a space inside a long line does not break the line.
It keeps indentation and trims spaces and tabs before a line feed and at the end of the block.
Inline code follows the line breaks of its paragraph.

The test `raw_line_labels_follow_typst_line_breaks` checks the breaks that [`split_newlines`](https://docs.rs/typst-syntax/0.15.1/typst_syntax/fn.split_newlines.html) recognizes.
A carriage return followed by a line feed counts as one break.
The test `a_raw_block_reports_each_highlighted_line_including_blank_lines` checks the widths in source order and rejects a missing or duplicate label on the last blank line.

The report reads the printed widths from the labelled boxes and subtracts both insets from the slot width.
E0402 identifies the widest line and gives its width and the available width.
When several lines share the greatest width, the report names the last one.

## Structure and reading order

Typst places [block quotations](https://typst.app/docs/reference/model/quote/) in the PDF structure as `BlockQuote` elements.
The theme supplies the indentation, so the emitter sets the horizontal padding of the quotation to zero.
The test `pdf_roles_preserve_the_labelled_frames` checks the positions and labels of the quotation and the page number.

The [deck tests](../../crates/sivi/tests/decks.rs) follow the references in the document's child array in PDFs from the pinned compiler.
They check the order of the headings, paragraphs, quotations, and figures in the compact output.
They also check the alternative text on a figure that shares an image with the theme.
