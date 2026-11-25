//! `polybius __demo-term`: a full-screen frame drawn with the hand-written terminal engine.
//!
//! Verification command for the coordinator: it exercises raw mode, the cell grid, the diffed
//! flush, layout, borders, markdown rendering and the input decoder against a real terminal
//! emulator. Keys, mouse reports, pastes and resizes are shown as they are decoded; `q` or
//! Escape leaves, and the screen is restored.

use std::time::{Duration, Instant};

use zc_term::layout::layout;
use zc_term::markdown;
use zc_term::node::{Border, Edges, Node, Rect, Size};
use zc_term::paint::paint;
use zc_term::theme::Theme;
use zc_term::wrap::{Line, Span};
use zc_term::{Event, KeyCode, Terminal};

const SAMPLE: &str = "# polybius terminal engine\n\nDrawn **without** any terminal-UI crate: std + libc only.\n\n- raw mode, alternate screen, diffed output\n- layout, borders, `markdown`\n\n| piece | state |\n|---|---|\n| kernel | ok |\n| widgets | ok |\n\n```rust\nfn main() { println!(\"hello\"); }\n```\n\nWide and combined text: \u{65e5}\u{672c}\u{8a9e} e\u{301} \u{1f600}\n";

/// Runs the demo until `q`, Escape or `limit` passes. Returns a one-line summary.
pub fn run(limit: Duration) -> Result<String, String> {
    let mut terminal =
        Terminal::open().map_err(|err| format!("cannot open the terminal: {err}"))?;
    let theme = Theme::dark();
    let started = Instant::now();
    let (mut frames, mut events, mut last) = (0usize, 0usize, String::from("(none yet)"));
    loop {
        let (cols, rows) = terminal.size();
        let inner_width = usize::from(cols.saturating_sub(4)).max(8);
        let body = markdown::render(SAMPLE, inner_width, &theme);
        let status = vec![
            Line::new(vec![Span::plain(format!(
                "size {cols}x{rows}   frames {frames}   events {events}"
            ))]),
            Line::new(vec![Span::plain(format!("last event: {last}"))]),
            Line::new(vec![Span::plain("press q or Esc to leave")]),
        ];
        let root = Node::column(vec![
            Node::boxed(
                Border::Rounded,
                Node::lines(body).padding(Edges {
                    top: 0,
                    right: 1,
                    bottom: 0,
                    left: 1,
                }),
            )
            .title(vec![Span::plain(" demo ")])
            .flex(1),
            Node::boxed(Border::Single, Node::lines(status))
                .title(vec![Span::plain(" input ")])
                .height(Size::Fixed(5)),
        ]);
        let tree = layout(
            &root,
            Rect {
                x: 0,
                y: 0,
                w: i32::from(cols),
                h: i32::from(rows),
            },
        );
        terminal.draw(|grid| {
            grid.clear();
            paint(&tree, grid);
        });
        terminal
            .flush()
            .map_err(|err| format!("flush failed: {err}"))?;
        frames += 1;

        let Some(event) = terminal
            .poll_event(Duration::from_millis(250))
            .map_err(|err| format!("input failed: {err}"))?
        else {
            if started.elapsed() >= limit {
                break;
            }
            continue;
        };
        events += 1;
        last = format!("{event:?}");
        if let Event::Key(key) = &event
            && matches!(key.code, KeyCode::Char('q') | KeyCode::Esc)
        {
            break;
        }
    }
    drop(terminal);
    Ok(format!(
        "demo ended after {frames} frames and {events} events; last event: {last}"
    ))
}
