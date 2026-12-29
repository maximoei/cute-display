/// The language of the screens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    English,
    Dutch,
}

impl Language {
    pub const ALL: [Self; 2] = [Self::English, Self::Dutch];

    /// In the language itself, so that a person finds their own.
    pub fn own_name(self) -> &'static str {
        self.pick("English", "Nederlands")
    }

    pub const fn pick(self, english: &'static str, dutch: &'static str) -> &'static str {
        match self {
            Self::English => english,
            Self::Dutch => dutch,
        }
    }
}

/// A text that is chosen before the language is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Translated {
    pub english: &'static str,
    pub dutch: &'static str,
}

impl Translated {
    pub const fn same_in_all(text: &'static str) -> Self {
        Self { english: text, dutch: text }
    }

    pub const fn to(self, language: Language) -> &'static str {
        language.pick(self.english, self.dutch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_given_in_the_language_asked_for() {
        let weather = Translated { english: "Weather", dutch: "Weer" };
        assert_eq!(Language::ALL.map(|language| weather.to(language)), ["Weather", "Weer"]);
        assert_eq!(Language::ALL.map(|language| Translated::same_in_all("Radar").to(language)), ["Radar", "Radar"]);
    }
}
