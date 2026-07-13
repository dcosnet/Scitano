/// Editor configuration.
///
/// Defaults match SciTE nano-compatibility expectations.
/// Future: deserialize from `~/.config/scitano/config.toml`.
#[derive(Debug, Default, Clone)]
pub struct Config {
    #[allow(dead_code)]
    pub default_tone: String,
    pub word_wrap: bool,
    pub show_line_numbers: bool,
    #[allow(dead_code)]
    pub tab_width: usize,
    pub auto_save_before_build: bool,
}

impl Config {
    /// Production-safe constructor with explicit defaults.
    #[allow(dead_code)]
    pub fn production() -> Self {
        Self {
            default_tone: "CandyPop".to_string(),
            word_wrap: true,
            show_line_numbers: false,
            tab_width: 4,
            auto_save_before_build: true,
        }
    }

    /// Validate config invariants. Returns first violation found.
    /// SEI CERT/MISRA: validate inputs at initialization, not deep in call stacks.
    #[allow(dead_code)]
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.tab_width == 0 {
            return Err("tab_width must be >= 1");
        }
        if self.tab_width > 32 {
            return Err("tab_width must be <= 32");
        }
        if !["CandyPop", "Matte"].contains(&self.default_tone.as_str()) {
            return Err("default_tone must be 'CandyPop' or 'Matte'");
        }
        Ok(())
    }
}