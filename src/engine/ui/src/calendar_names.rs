use domain::calendar::Weekday;
use domain::language::Language;

pub fn weekday(day: Weekday, language: Language) -> &'static str {
    match day {
        Weekday::Monday => language.pick("Monday", "Maandag"),
        Weekday::Tuesday => language.pick("Tuesday", "Dinsdag"),
        Weekday::Wednesday => language.pick("Wednesday", "Woensdag"),
        Weekday::Thursday => language.pick("Thursday", "Donderdag"),
        Weekday::Friday => language.pick("Friday", "Vrijdag"),
        Weekday::Saturday => language.pick("Saturday", "Zaterdag"),
        Weekday::Sunday => language.pick("Sunday", "Zondag"),
    }
}

/// Within a sentence, where Dutch writes it without a capital.
pub fn weekday_in_sentence(day: Weekday, language: Language) -> String {
    let name = weekday(day, language);
    match language {
        Language::English => name.into(),
        Language::Dutch => name.to_lowercase(),
    }
}

pub fn short_weekday(day: Weekday, language: Language) -> &'static str {
    let letters = match language {
        Language::English => 3,
        Language::Dutch => 2,
    };
    weekday(day, language).get(..letters).unwrap_or_default()
}

pub fn month(month: u8, language: Language) -> Option<&'static str> {
    const ENGLISH: [&str; 12] =
        ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    const DUTCH: [&str; 12] =
        ["januari", "februari", "maart", "april", "mei", "juni", "juli", "augustus", "september", "oktober", "november", "december"];
    let months = match language {
        Language::English => ENGLISH,
        Language::Dutch => DUTCH,
    };
    months.get(usize::from(month).checked_sub(1)?).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_names_are_as_long_as_the_language_writes_them() {
        assert_eq!(short_weekday(Weekday::Wednesday, Language::English), "Wed");
        assert_eq!(short_weekday(Weekday::Wednesday, Language::Dutch), "Wo");
    }

    #[test]
    fn dutch_writes_a_day_without_a_capital_in_a_sentence() {
        assert_eq!(weekday_in_sentence(Weekday::Thursday, Language::English), "Thursday");
        assert_eq!(weekday_in_sentence(Weekday::Thursday, Language::Dutch), "donderdag");
    }

    #[test]
    fn months_go_from_1_to_12() {
        assert_eq!(month(9, Language::English), Some("September"));
        assert_eq!(month(3, Language::Dutch), Some("maart"));
        assert_eq!(month(0, Language::English), None);
        assert_eq!(month(13, Language::Dutch), None);
    }
}
