# Lane f07 status: zc-term layout, painting, wrapping, markdown, widgets

Check commands (all from the repository root):

- `ZC_LANE=f07 ./x mine -p zc-term`: no diagnostics in the lane's files, whole build 0 errors and 0 warnings.
- `ZC_LANE=f07 timeout 300 ./x test -p zc-term`: `test result: ok. 325 passed; 0 failed` (194 of them in the lane's files, 131 are lane f06's).
- `ZC_LANE=f07 ./x clippy -p zc-term --all-targets`: nothing in the lane's files.

| file | lines | tests | status |
|---|---|---|---|
| crates/zc-term/src/node.rs | 734 | 7 | done |
| crates/zc-term/src/layout.rs | 1421 | 31 | done |
| crates/zc-term/src/paint.rs | 555 | 16 | done |
| crates/zc-term/src/wrap.rs | 905 | 26 | done |
| crates/zc-term/src/theme.rs | 751 | 10 | done |
| crates/zc-term/src/markdown.rs | 1394 | 39 | done |
| crates/zc-term/src/widgets/text.rs | 235 | 7 | done |
| crates/zc-term/src/widgets/scroll.rs | 463 | 12 | done |
| crates/zc-term/src/widgets/textarea.rs | 2369 | 30 | done |
| crates/zc-term/src/widgets/list.rs | 1063 | 16 | done |

Every test runs without a terminal: layout rectangles, painting compared as grid text dumps (`Grid::text_lines`) and cell styles, markdown fixtures, scripted and randomised editing sessions.

## API as built (differences from the sketch in docs/FOUNDATIONS.md f07)

- `node::Rect` has `i32` fields (a scroll viewport shows content that starts above the screen); `Rect::new` takes anything that is `Into<i32>`, `Rect::from_size(cols, rows)` takes `u16`. `hit_test(&LayoutTree, x: u16, y: u16)` and `LayoutTree::scroll_at(x, y)` take screen cells.
- `layout(&Node, Rect)`: the root always fills the given area (its own sizes are ignored). `LayoutTree` owns everything painting needs, so the `Node` tree can be dropped after layout. Nodes entirely outside the visible area (scrolled out) keep their rectangle but their content is not laid out.
- `Node::scroll(&ScrollState, child)`: after layout, give the measured sizes back with `tree.scroll_metrics(id)` and `ScrollState::apply_metrics` (the node needs an `.id(..)` for the lookup). Follow-tail, page keys, wheel and the scrollbar thumb live in `ScrollState`.
- `paint(&LayoutTree, &mut Grid)` returns nothing; the text cursor is requested with `Canvas::set_cursor`, which stores it in `Grid::cursor`. A node's `fill` is laid under everything inside it (styles are patched over it with `Style::patch`).
- `Node::custom(Fn(&mut Canvas) + 'static)` keeps the painter in an `Rc`, so a `Node` is not `Send` (trees are built and consumed on the UI thread). Extra node kinds beyond the sketch: `Node::stack` (layers), `Node::lines` (several hard-broken rows), `Node::label`.
- `wrap`: `wrap(spans, width)`, `wrap_with`, `wrap_line`, `wrap_lines`, `truncate_with_ellipsis(&str, cols) -> String`, `truncate_spans`; plus `soft_rows`, `column_of`, `offset_at_column` for the editor. `Line` carries `LineMeta` (heading level, quote, `Code { lang }`, rule, table).
- `markdown::render` follows CommonMark for unfinished input (a stray `**` stays visible); `markdown::render_streaming` first closes inline constructs left open at the end (`close_open_constructs`). An open code fence renders as a code block to the end. A table without its delimiter row stays plain text until the delimiter arrives.
- `TextArea::lines_for_render(&self, width) -> Vec<Line>` returns all wrapped rows; scrolling happens in the painter of `TextArea::node(rows, focused)`. Enter returns `Outcome::Submit`; Ctrl+J inserts a newline (the TypeScript binding submits on a line feed, but the f06 decoder reports Ctrl+J as its own key). History hook: `Outcome::HistoryPrev` / `HistoryNext` when Up / Down cannot move.
- `TextArea` and `ListState` remember the drawn width, height and scroll row in a small shared `Rc<Cell>` filled by their painter (so up/down and page keys know the wrap width and page size after the first frame). Cloning a state does not share it.
- `theme::Theme` maps `Role` (the 53 tokens of `TuiThemeTokens` plus eight derived roles: selection, cursor, placeholder, scroll track and thumb, inline code, code block, thinking) to `Style`; `Theme::dark()` and `Theme::light()` carry the TypeScript values, `thinkingOpacity` becomes the blended `Role::Thinking` colour.

## Not verified

- Nothing was run on a real terminal (the brief asks for tests without one): the interplay of `Terminal::draw`, `layout`, `paint` and a live resize is untested here.
- Layout cost on very large trees (thousands of nodes in a scroll) is not benchmarked; text is wrapped once per node and width and invisible subtrees are skipped, but there is no measurement.
- The pure-logic TypeScript tests for `app-terminal-width.ts` (`wordWrappedLineCount`, `truncateDisplay`) were not ported as such; wrapping is covered by `wrap.rs` tests against the grapheme widths of `width.rs`, not by the JS table of wide ranges.
- Wide-character wrapping follows `width.rs`; a terminal that disagrees with `unicode-width` about a glyph shows a shifted row.

No requests to the coordinator (the crate-root re-exports are not needed: other lanes use the module paths).
