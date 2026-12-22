//! `chat_tool_view`: how a reply's parts are drawn in the transcript, in the order they
//! happened: a thought row per step (`+ Thought`, `Thinking...` while it streams, the reasoning
//! under it when unfolded), a tool row per call as the original TUI draws it (title, summary
//! rows, result display, output, error; the ported `zc_tui::app_tool_components`), and the
//! answer text as markdown. One empty row separates the parts, as the original's margins do.
//!
//! A Bash or TaskOutput row shows every line of its output, wrapped to the width (the user's
//! order, BRIEF-24: `zc_tui::app_tool_components::screen_tool_part_rows`; the original cuts at
//! eight lines and shows none in the live main transcript); the other tools keep the original's
//! rows.

use zc_term::markdown;
use zc_term::theme::{Role, Theme};
use zc_term::wrap::{self, Line, Span};
use zc_tui::app_model::ThoughtStatus;
use zc_tui::app_thought_components::thought_row_text;
use zc_tui::app_tool_components::{ToolRowTone, screen_tool_part_rows};

use crate::chat_parts::PartKind;
use crate::chat_state::{Phase, Reply};

/// Appends the rows of `reply`. `expanded` says whether a thought (by part id) is unfolded;
/// every thought row's index and part id go into `thoughts` (a click on that row folds it).
pub fn reply_rows(
    out: &mut Vec<Line>,
    thoughts: &mut Vec<(usize, u64)>,
    reply: &Reply,
    width: usize,
    theme: &Theme,
    expanded: &dyn Fn(u64) -> bool,
) {
    let inner = width.saturating_sub(2).max(1);
    let muted = theme.style(Role::TextMuted);
    let streaming = reply.phase == Phase::Streaming;
    // One dim row when the built-in memory recalled earlier turns for this prompt.
    if let Some(count) = reply.recalled {
        let noun = if count == 1 { "turn" } else { "turns" };
        indented(
            out,
            vec![Line::plain(
                format!("memory: {count} earlier {noun} recalled"),
                muted,
            )],
        );
        out.push(Line::empty());
    }
    // The lines printed while the reply streamed stand after the step they came in.
    let mut notices = reply.notices.iter().peekable();
    for part in &reply.parts.parts {
        while let Some(line) = notices.next_if(|line| line.step < part.step) {
            crate::chat_view::notice_rows(out, &line.text, line.error, width, theme);
        }
        match &part.kind {
            PartKind::Thought(thought) => {
                if thought.text.trim().is_empty() && thought.status == ThoughtStatus::Thought {
                    continue;
                }
                let open = expanded(part.id);
                let style = if thought.status == ThoughtStatus::Thinking && streaming {
                    theme.style(Role::Accent)
                } else {
                    muted
                };
                thoughts.push((out.len(), part.id));
                indented(
                    out,
                    vec![Line::plain(thought_row_text(thought, open), style)],
                );
                if open {
                    indented(
                        out,
                        wrap::wrap(
                            &[Span::new(
                                thought.text.trim().to_string(),
                                theme.style(Role::Thinking),
                            )],
                            inner,
                        ),
                    );
                }
                out.push(Line::empty());
            }
            PartKind::Tool(call) => {
                for row in screen_tool_part_rows(&call.view, inner) {
                    let style = theme.style(role_of(row.tone));
                    indented(out, wrap::wrap(&[Span::new(row.text, style)], inner));
                }
                out.push(Line::empty());
            }
            PartKind::Text(text) => {
                if text.text.is_empty() {
                    continue;
                }
                let body = if streaming {
                    markdown::render_streaming(&text.text, inner, theme)
                } else {
                    markdown::render(&text.text, inner, theme)
                };
                indented(out, body);
                out.push(Line::empty());
            }
            // The user's feedback on a plan, steered into the turn: drawn as the user's prompt.
            PartKind::FollowUp(text) => crate::chat_view::user_rows(out, text, width, theme),
            // A compaction inside the turn: the separator row where it happened.
            PartKind::Compaction(entry) => {
                out.push(crate::chat_view::compaction_row(
                    &entry.timeline,
                    width,
                    theme,
                ));
                out.push(Line::empty());
            }
            PartKind::Continuation(_) | PartKind::Reminder(_) => {}
        }
    }
    for line in notices {
        crate::chat_view::notice_rows(out, &line.text, line.error, width, theme);
    }
    match &reply.phase {
        Phase::Stopped => {
            indented(out, vec![Line::plain("interrupted", muted)]);
            out.push(Line::empty());
        }
        Phase::Failed(message) => {
            indented(
                out,
                wrap::wrap(
                    &[Span::new(
                        format!("error: {message}"),
                        theme.style(Role::Error),
                    )],
                    inner,
                ),
            );
            out.push(Line::empty());
        }
        Phase::Streaming | Phase::Done => {}
    }
}

/// The theme role of a tool row tone (the palette names of the original component).
pub fn role_of(tone: ToolRowTone) -> Role {
    match tone {
        ToolRowTone::Muted => Role::TextMuted,
        ToolRowTone::Success => Role::Success,
        ToolRowTone::Danger => Role::Error,
        ToolRowTone::Accent => Role::Accent,
        ToolRowTone::Warning => Role::Warning,
        ToolRowTone::DiffAdded => Role::DiffAdded,
        ToolRowTone::DiffRemoved => Role::DiffRemoved,
        ToolRowTone::DiffMeta => Role::DiffLineNumber,
        ToolRowTone::DiffContext => Role::DiffContext,
    }
}

/// Appends `lines` with the one-cell left padding of a row.
fn indented(out: &mut Vec<Line>, lines: Vec<Line>) {
    for mut line in lines {
        line.spans.insert(0, Span::plain(" "));
        out.push(line);
    }
}
