# Typst layout checks

The [boundary tests](../../crates/sivi-typst/tests/boundary.rs) use Typst 0.15.1.
They check how the compiler lays out a document and what the adapter can read from it.
An upgrade must pass the same checks.

## Pages and placement

`typst_recovers_the_original_text_from_each_string_literal` reads each string literal back from metadata and compares it with the input.
`each_slide_marker_lands_on_its_own_page` checks the page numbers of consecutive slides separated by `pagebreak()`.
`a_placed_region_that_overflows_the_page_never_adds_a_page` shows that `place` can draw below a page without adding a page.
`a_missing_marker_is_an_error_and_never_a_verdict` expects the adapter to reject missing and duplicate markers.
`the_pdf_bytes_depend_on_the_inputs_alone` compares two PDF exports with the same inputs and checks that the timestamp supplies the only date.

`measure_at_the_region_width_reports_the_full_stack_height` measures the total height of the content at the width of the region.
`a_labelled_frame_starts_at_the_measured_vertical_offset` checks the position of the frame after vertical alignment, including when no space remains.
`a_labelled_block_keeps_its_whole_height_only_where_the_area_around_it_has_room` shows that a finite area can limit the height of a block.
`an_item_belongs_to_the_innermost_labelled_box_around_it` follows nested groups to find the label closest to each item.
`every_labelled_box_needs_one_matching_entry_in_the_emitter_protocol` requires each box label to appear once in the document and once in the protocol.

## Line layout

The [line box](../spec/theme-format.md#baselines-and-gaps) measures one em even when a line mixes families.
`inline_code_keeps_the_block_gap_and_the_list_gap` checks the pitch of repeated paragraphs and list items with a second font.
`a_trailing_blank_code_line_takes_the_same_space_as_a_printed_line` checks the total height with both insets.

For a 56 pt display in `studio`, two lines of Japanese have baselines 70 pt apart.
The distance stays at 70 pt when either line contains Latin letters.

`text_leaves_land_inside_the_region_that_placed_them` applies group transforms to text boxes with `bounds` edges and checks their positions.
`japanese_text_wraps_at_the_region_width_without_spaces` checks wrapping and font coverage for Japanese text without spaces.
`an_unbreakable_code_line_leaves_the_region_to_the_right` finds a wide line in the frame even when `measure` returns the width of the region.
`a_label_around_the_text_of_an_item_or_of_a_quotation_moves_nothing` compares positions with and without labels in lists and quotations.
`a_word_wider_than_a_column_passes_the_frame_of_its_label_by_its_whole_excess` checks the available width for both directions of text in all three alignments.
`a_word_wider_than_its_block_passes_the_sides_that_its_alignment_leaves_free` checks which edges a long word crosses when the text aligns left, right, or center.
`a_period_at_the_end_of_a_right_aligned_line_stays_inside_the_block_without_overhang` keeps the final period inside a line with `overhang: false`.

`a_clip_limits_glyph_ink_but_preserves_the_advance_and_the_labelled_frame` checks that clipping the ink preserves the advance and frame size.
`the_sample_tracks_each_weight_size_and_baseline_even_inside_a_clip` checks the sample at two weights and sizes on five baselines.
`a_text_baseline_can_fall_outside_its_labelled_frame` moves the baseline past each edge without changing the frame height.
`a_line_counts_from_its_pen_to_its_last_advance_and_a_shape_without_its_stroke` checks the last advance without trailing space, the bounds of a shape without its stroke, and the `extent` of a mark.
`a_heading_under_show_set_rules_measures_as_its_lines` removes the extra spacing and size of a heading with `show` rules and checks the resulting height.

## Font selection

The theme check and the compiler share one font book.
`the_world_reads_the_same_font_files_in_the_order_of_the_digest` checks the file order and contents.
`the_sample_follows_typst_weight_and_style_selection` checks the bounds for fixed, variable, and italic faces.
Each family contributes all available letters from `ÉÅÇgj国`, including letters in earlier families.
Kani checks the [comparison](../../crates/sivi-core/src/theme_rules.rs) at two independent font scales.

`theme_files_add_faces_in_order_after_the_bundled_fonts` checks the order of theme fonts after the bundled fonts and skips empty files.
`a_character_no_bundled_font_has_is_reported_as_a_missing_glyph` checks that the adapter reports missing characters when `glyph.id` equals zero.
`a_family_outside_the_bundle_is_a_warning_the_adapter_surfaces` checks that the adapter passes on an `unknown font family` warning.
`a_variable_font_sets_the_weight_the_text_asks_for` checks the weight axis of a single font file.
`a_font_stack_falls_through_to_the_family_that_has_the_glyph` checks the first available family for each character with `fallback: false` to exclude system fonts.

`raw_takes_its_font_only_from_a_show_set_rule` compares a plain font setting with `show raw: set text(font: ...)`.
Only the `show` rule overrides the default font of `raw` and uses the bundled fonts when fallback is off.
`every_carried_scheme_loads_as_a_raw_theme_and_paints_a_keyword_with_its_keyword_color` checks each bundled Base16 scheme through `raw(theme:)`.
The test compares keyword and function colors and checks the surrounding fill for a token that uses the foreground color.

## Images, shapes, and rules

`an_svg_offset_cannot_point_into_the_generated_source` compares an unknown name in the generated source with a syntax error inside an SVG.
Only the unknown name has a range in the generated source.
`changing_the_source_keeps_the_image_and_its_path` replaces the source and checks that the compiler still reports the path of the damaged SVG.

The [title test](../../crates/sivi/tests/geometry.rs) wraps two runs of inline code.
In plain, both backgrounds measure 48 pt, with 9.6 pt between them.
A second title has a marker over each run and in its subtitle.
The test checks the gap between the bands and the position of the rule in editorial.

`a_covering_image_reaches_past_its_box_as_an_item_and_reads_back_as_the_box_it_shows_through` checks the visible bounds of a vector image after clipping.
`a_crop_keeps_the_printed_scale_of_an_image_inside_the_same_window` places a raster image of 10 × 5 pixels in a window 5 pt wide.
The resolution drops from 144 to 72 pixels per inch when `cover` doubles the width that `contain` uses.

`a_stack_shares_height_only_after_reserving_a_box_per_picture` places a caption between two copies of a raster image.
It checks the positions and heights of the three boxes and the printed width of each picture.

`a_translucent_decoration_keeps_its_alpha_and_lies_behind_the_text` checks the opacity of a highlight and underline and their position behind the text.
`a_gradient_fill_reaches_the_frame_as_a_gradient_paint_inside_its_clip` checks the paint of a gradient and the visible bounds of the rectangle.
`a_leaf_carries_the_paint_that_fills_it_and_the_paint_of_its_edge` checks sRGB colors and opacity for shape fills, outlines, and text.
`an_item_painted_with_a_repeated_pattern_is_an_error_and_never_a_leaf_without_paint` checks that the adapter rejects `tiling`.

`the_line_beside_a_block_is_centered_on_its_edge_until_an_outset_moves_it_inside` moves a stroke inside the block with a negative `outset` of half the stroke width.
`a_table_stroke_that_names_one_side_keeps_the_default_line_on_the_others` checks that `rest: none` removes default black lines on the remaining sides.
`a_table_labels_its_cells_and_rules_only_the_data_columns` checks labels on empty cells and limits row rules to the columns and gutters.

## What the adapter trusts and what it checks

The adapter trusts Typst's line breaking, shaping, and `measure` function.
It returns a `ReadBackError` for a missing or duplicate marker, a box without a matching label, or a value of the wrong type.
It also rejects lengths with an `em` component and lengths beyond the core's range.

The [core](../../crates/sivi-core/src/report.rs) matches each measurement to its slide and region.
The core reports `E0902` for each requested region with no measurement or more than one measurement.
The check applies even when the record count matches the request.
The core reports `E0001` once for each unexpected combination of slide and region, including repeated entries.
A misplaced frame produces `E0903` and names the expected vertical position.

The emitter calls [`measure`](https://typst.app/docs/reference/layout/measure/) once for the complete [stack](https://typst.app/docs/reference/layout/stack/) in each region.
The adapter reads the height from [metadata](https://typst.app/docs/reference/introspection/metadata/) and the positions from the labelled frames.
The core subtracts the top of the stack from each outer block's bottom edge.
The difference includes the gaps between blocks and excludes the offset for vertical alignment.
A missing or repeated block number or a decrease in height produces `E0903`.
Equal heights let an empty block share an edge with its predecessor.
A quotation has a separate label on its paragraph, so the width check includes the indentation and the split counts the quotation once.

[E0401](../diagnostics.md#e0401) counts the units that fit in the first block that overflows.
A list item includes all its children.
Table rows start below the header, and the tallest cell sets the bottom edge of each row.
The report adds the bottom inset to the lowest cell or code line before comparing heights.
The comparison includes earlier blocks, gaps, and the tolerance of 0.010 pt.
An image has no line count.

For [pictures in a stack](../adr/pictures-take-the-height-text-leaves.md), the emitter reserves one em per picture at the size of the slot's text.
One call to `measure` includes the text, the gaps, and the reserved boxes.
Each picture gets an equal share of any space left over.
On overflow, the boxes keep their reserved height, so the split falls between whole blocks.
The walker checks the heights after placement and reads the printed size inside each box.

Spare height equals available height minus measured height, or zero if the content overflows.
Top, middle, and bottom alignment leave none, half, and all the spare height before the content.
The core rounds a half millipoint down when it computes the offset.
The adapter rounds the coordinates of each edge, so the resulting heights can differ by one millipoint.
The comparison uses the [ten-millipoint tolerance](../adr/fixed-point-lengths-in-millipoints.md).

The adapter reads the baseline from the pen position and the [width of the text run](https://docs.rs/typst/0.15.1/typst/text/struct.TextItem.html#method.width).
Accents and descenders change the [bounds of the ink](https://docs.rs/typst/0.15.1/typst/text/struct.TextItem.html#method.bbox) without moving the baseline.
The core reports `E0903` if the baseline passes the top or bottom of its innermost labelled frame by more than the tolerance.
Runs on one baseline in the same frame share one diagnostic.

The adapter reads the outlines of `ÉÅÇgj国` with the [same face](https://docs.rs/typst/0.15.1/typst/text/struct.FontInstance.html#method.ttf) that Typst uses for the run.
It measures the available letters once per font instance and scales the vertical limits to the size of the text.
It translates the limits to the baseline on the page.
A clip narrows the visible ink and leaves the [sample](../adr/ink-crosses-both-sample-and-slot.md) intact.
Only ink outside the sample can trigger an error at the top or bottom of a slot.

`World::today` returns `None`, so a theme that asks for the date fails to compile.
The font book holds only the bundled fonts and the theme's font files.

## Compiler warnings

Typst 0.15.1 reports unstable layout with the summary `document did not converge within five attempts`.
The compiler returns a document in that case, but the positions can change on another pass.
The [diagnostic catalog](../../crates/sivi-core/src/diagnostic.rs) assigns `E0901` to the summary and `W0901` to the details and other compiler warnings.

The [command tests](../../crates/sivi/tests/cli.rs) check both paths.
`only_the_convergence_summary_earns_the_internal_exit_status` makes a label appear on one pass and disappear on the following pass.
`a_typst_warning_keeps_the_page_and_its_compiler_hints` checks an SVG with a `foreignObject` element.
The page remains available, and `--deny-warnings` changes the exit status from 0 to 1.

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
It gives the block room beyond the slot to keep a long line intact even at a space.
It keeps indentation and trims spaces and tabs before a line feed and at the end of the block.
Inline code follows the line breaks of its paragraph.

Typst can omit the height of a final empty line in highlighted code.
A [hidden](https://typst.app/docs/reference/layout/hide/) nonbreaking space in a box of zero width preserves the height of the current font.
The space adds no ink or width to the line.

The test `raw_line_labels_follow_typst_line_breaks` checks the breaks that [`split_newlines`](https://docs.rs/typst-syntax/0.15.1/typst_syntax/fn.split_newlines.html) recognizes.
A carriage return followed by a line feed counts as one break.
The test `a_raw_block_reports_each_highlighted_line_including_blank_lines` checks the widths and heights in source order and rejects a missing or duplicate label on the last blank line.

The report reads the printed widths from the labelled boxes and subtracts both insets from the slot width.
E0402 identifies the widest line and gives its width and the available width.
When two or more lines share the greatest width, the report names the last one.

## Structure and reading order

Typst places [block quotations](https://typst.app/docs/reference/model/quote/) in the PDF structure as `BlockQuote` elements.
The theme supplies the indentation, so the emitter sets the horizontal padding of the quotation to zero.
The test `pdf_roles_preserve_the_labelled_frames` checks the positions and labels of the quotation and the page number.

The [deck tests](../../crates/sivi/tests/decks.rs) follow the references in the document's child array in PDFs from the pinned compiler.
They check the order of the headings, paragraphs, quotations, and figures in the compact output.
They also check the alternative text on a figure that shares an image with the theme.
