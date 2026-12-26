//! Scitano's editor widget: a monospace code editor with a line-number and
//! fold gutter, indentation folding, whitespace / end-of-line markers, soft
//! wrap and syntax highlighting. It replaces iced's `text_editor`, which
//! cannot fold, mark whitespace or report its scroll position.

mod buffer;
mod widget;

pub use buffer::{Action, Content, Edit, Motion};
pub use widget::code_editor;
