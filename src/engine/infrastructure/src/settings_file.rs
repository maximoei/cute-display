use conf_text::ConfText;
use domain::language::Language;
use domain::settings::{BacklightBrightness, BacklightDuration, Look, ReadingLamp, SettingsRecord, SettingsStore, WhiteOnBlack};
use hal::storage::FileStorage;


use crate::conf_file;

pub const FILE_NAME: &str = "settings.conf";

const BACKLIGHT: &str = "backlight";
const BACKLIGHT_BRIGHTNESS: &str = "backlight_brightness";
const READING_LAMP: &str = "reading_lamp";
const LOOK: &str = "look";
const WHITE_ON_BLACK: &str = "white_on_black";
const LANGUAGE: &str = "language";

const BACKLIGHT_VALUES: [(BacklightDuration, &str); 4] = [
    (BacklightDuration::FiveSeconds, "5s"),
    (BacklightDuration::TenSeconds, "10s"),
    (BacklightDuration::ThirtySeconds, "30s"),
    (BacklightDuration::Always, "always"),
];

const READING_LAMP_VALUES: [(ReadingLamp, &str); 5] = [
    (ReadingLamp::Off, "off"),
    (ReadingLamp::TenPercent, "10%"),
    (ReadingLamp::ThirtyPercent, "30%"),
    (ReadingLamp::FiftyPercent, "50%"),
    (ReadingLamp::Full, "100%"),
];

const LOOK_VALUES: [(Look, &str); 2] = [(Look::Full, "full"), (Look::Minimal, "minimal")];

const WHITE_ON_BLACK_VALUES: [(WhiteOnBlack, &str); 3] = [(WhiteOnBlack::Never, "never"), (WhiteOnBlack::AtNight, "at night"), (WhiteOnBlack::Always, "always")];

const LANGUAGE_VALUES: [(Language, &str); 2] = [(Language::English, "english"), (Language::Dutch, "dutch")];

pub struct SettingsFile<S> {
    storage: S,
}

impl<S: FileStorage> SettingsFile<S> {
    pub fn new(storage: S) -> Self {
        Self { storage }
    }
}

impl<S: FileStorage + Send> SettingsStore for SettingsFile<S> {
    fn load(&mut self) -> Option<SettingsRecord> {
        match conf_file::read(&self.storage, FILE_NAME) {
            Ok(conf) => conf.map(|conf| decode(&conf)),
            Err(fault) => {
                log::warn!("settings: {fault}; starting on the defaults");
                None
            }
        }
    }

    fn save(&mut self, record: &SettingsRecord) {
        if let Err(fault) = self.storage.write(FILE_NAME, encode(record).as_bytes()) {
            log::warn!("settings: {fault}; the change holds until the power goes");
        }
    }
}

pub struct Unkept;

impl SettingsStore for Unkept {
    fn load(&mut self) -> Option<SettingsRecord> {
        None
    }

    fn save(&mut self, _: &SettingsRecord) {}
}

fn name_of<T: PartialEq + Copy>(values: &[(T, &'static str)], value: T) -> &'static str {
    values.iter().find(|(v, _)| *v == value).map_or("", |(_, name)| name)
}

fn value_of<T: Copy>(values: &[(T, &str)], name: Option<&str>) -> Option<T> {
    values.iter().find(|(_, n)| Some(*n) == name).map(|(value, _)| *value)
}

fn brightness_of(text: &str) -> Option<BacklightBrightness> {
    let percent: f32 = text.strip_suffix('%')?.trim().parse().ok()?;
    (0.0..=100.0).contains(&percent).then(|| BacklightBrightness::tenths_of_percent((percent * 10.0).round() as u16))
}

fn encode(record: &SettingsRecord) -> String {
    let brightness = record.backlight_brightness.to_string();
    ConfText::render(&[
        (BACKLIGHT, name_of(&BACKLIGHT_VALUES, record.backlight)),
        (BACKLIGHT_BRIGHTNESS, &brightness),
        (READING_LAMP, name_of(&READING_LAMP_VALUES, record.reading_lamp)),
        (LOOK, name_of(&LOOK_VALUES, record.look)),
        (WHITE_ON_BLACK, name_of(&WHITE_ON_BLACK_VALUES, record.white_on_black)),
        (LANGUAGE, name_of(&LANGUAGE_VALUES, record.language)),
    ])
}

fn decode(conf: &ConfText) -> SettingsRecord {
    let defaults = SettingsRecord::default();
    SettingsRecord {
        backlight: value_of(&BACKLIGHT_VALUES, conf.get(BACKLIGHT)).unwrap_or(defaults.backlight),
        backlight_brightness: conf.get(BACKLIGHT_BRIGHTNESS).and_then(brightness_of).unwrap_or(defaults.backlight_brightness),
        reading_lamp: value_of(&READING_LAMP_VALUES, conf.get(READING_LAMP)).unwrap_or(defaults.reading_lamp),
        look: value_of(&LOOK_VALUES, conf.get(LOOK)).unwrap_or(defaults.look),
        white_on_black: value_of(&WHITE_ON_BLACK_VALUES, conf.get(WHITE_ON_BLACK)).unwrap_or(defaults.white_on_black),
        language: value_of(&LANGUAGE_VALUES, conf.get(LANGUAGE)).unwrap_or(defaults.language),
    }
}

#[cfg(test)]
mod tests {
    use hal_testing::storage::FakeFileStorage;

    use super::*;

    #[test]
    fn every_record_comes_back_as_it_was_saved() {
        let mut file = SettingsFile::new(FakeFileStorage::default());
        for (backlight, _) in BACKLIGHT_VALUES {
            for (reading_lamp, _) in READING_LAMP_VALUES {
                for (look, _) in LOOK_VALUES {
                    let record = SettingsRecord { backlight, backlight_brightness: BacklightBrightness::percent(7), reading_lamp, look, ..Default::default() };
                    file.save(&record);
                    assert_eq!(file.load(), Some(record));
                }
            }
        }
    }

    #[test]
    fn the_language_comes_back_as_it_was_saved() {
        let mut file = SettingsFile::new(FakeFileStorage::default());
        for (language, _) in LANGUAGE_VALUES {
            let record = SettingsRecord { language, ..Default::default() };
            file.save(&record);
            assert_eq!(file.load(), Some(record));
        }
    }

    #[test]
    fn white_on_black_comes_back_as_it_was_saved() {
        let mut file = SettingsFile::new(FakeFileStorage::default());
        for (white_on_black, _) in WHITE_ON_BLACK_VALUES {
            let record = SettingsRecord { white_on_black, ..Default::default() };
            file.save(&record);
            assert_eq!(file.load(), Some(record));
        }
    }

    #[test]
    fn every_brightness_comes_back_as_it_was_saved() {
        let mut file = SettingsFile::new(FakeFileStorage::default());
        for tenths in 0..=1000 {
            let record = SettingsRecord { backlight_brightness: BacklightBrightness::tenths_of_percent(tenths), ..Default::default() };
            file.save(&record);
            assert_eq!(file.load(), Some(record));
        }
    }

    #[test]
    fn the_file_is_named_settings_conf() {
        let storage = FakeFileStorage::default();
        SettingsFile::new(storage.clone()).save(&SettingsRecord::default());
        assert!(storage.contains("settings.conf"));
    }

    #[test]
    fn no_file_is_no_record() {
        assert_eq!(SettingsFile::new(FakeFileStorage::default()).load(), None);
    }

    #[test]
    fn a_damaged_line_loses_only_its_own_setting() {
        let storage = FakeFileStorage::with(FILE_NAME, "backlight = forever\nbacklight_brightness = 101%\n# a comment\nreading_lamp = 50%\nvolume = 11\n");
        let record = SettingsFile::new(storage).load();
        assert_eq!(record, Some(SettingsRecord { reading_lamp: ReadingLamp::FiftyPercent, ..Default::default() }));
    }

    #[test]
    fn the_file_is_readable_by_a_person() {
        let text = encode(&SettingsRecord { backlight: BacklightDuration::ThirtySeconds, backlight_brightness: BacklightBrightness::tenths_of_percent(3), reading_lamp: ReadingLamp::ThirtyPercent, look: Look::Minimal, white_on_black: WhiteOnBlack::AtNight, language: Language::Dutch });
        assert_eq!(text, "backlight = 30s\nbacklight_brightness = 0.3%\nreading_lamp = 30%\nlook = minimal\nwhite_on_black = at night\nlanguage = dutch\n");
    }
}
