/// Editor view and build settings for the session.
///
/// Scitano keeps these in memory; the View and Build menus change them.
#[derive(Debug, Default, Clone)]
pub struct Config {
    pub word_wrap: bool,
    pub show_line_numbers: bool,
    /// Mark spaces (·) and tabs (→) in the buffer.
    pub show_whitespace: bool,
    /// Mark the end of each line with its line ending (LF / CRLF).
    pub show_line_endings: bool,
    pub auto_save_before_build: bool,
}

impl Config {
    /// The settings Scitano starts with: word wrap on, save before build.
    pub fn production() -> Self {
        Self {
            word_wrap: true,
            show_line_numbers: false,
            show_whitespace: false,
            show_line_endings: false,
            auto_save_before_build: true,
        }
    }
}
