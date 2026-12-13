/// 表示言語。アプリ内の文言は日本語と英語に対応する。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Japanese,
    English,
}

impl Lang {
    /// 現在の言語の文字列を返す。
    pub fn pick(self, ja: &'static str, en: &'static str) -> &'static str {
        match self {
            Lang::Japanese => ja,
            Lang::English => en,
        }
    }

    /// 動的に組み立てた文字列から現在の言語を選ぶ。
    pub fn pick_owned(self, ja: String, en: String) -> String {
        match self {
            Lang::Japanese => ja,
            Lang::English => en,
        }
    }
}

/// OSの優先言語から解決する。英語圏なら英語、それ以外は日本語。
pub fn system_lang() -> Lang {
    for var in ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"] {
        if let Ok(value) = std::env::var(var) {
            let lower = value.to_lowercase();
            if lower.starts_with("en") {
                return Lang::English;
            }
            if lower.starts_with("ja") {
                return Lang::Japanese;
            }
        }
    }
    Lang::Japanese
}
