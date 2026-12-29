mod description;
mod drawing;
mod minimal_drawing;
mod ui_state;

use std::hash::{DefaultHasher, Hash, Hasher};

use domain::apps::{AppId, Foreground};
use domain::firmware_update::{FirmwareUpdate, UpdateState};
use domain::language::{Language, Translated};
use domain::settings::{BacklightBrightness, BacklightDuration, Look, ReadingLamp, Settings, WhiteOnBlack};

pub use ui_state::{AppRow, Choice, Current, SettingRow, SystemUiState};

use crate::app_screen::Screen;
use crate::controls::{Button, Input};
use crate::mark::Mark;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Setting {
    Backlight,
    Brightness,
    ReadingLamp,
    Look,
    WhiteOnBlack,
    Language,
    Update,
}

impl Setting {
    const ALL: [Self; 7] = [Self::Backlight, Self::Brightness, Self::ReadingLamp, Self::Look, Self::WhiteOnBlack, Self::Language, Self::Update];

    fn name(self, language: Language) -> &'static str {
        match self {
            Self::Backlight => language.pick("Backlight", "Schermlicht"),
            Self::Brightness => language.pick("Brightness", "Helderheid"),
            Self::ReadingLamp => language.pick("Reading lamp", "Leeslamp"),
            Self::Look => language.pick("Look", "Weergave"),
            Self::WhiteOnBlack => language.pick("White on black", "Wit op zwart"),
            Self::Language => language.pick("Language", "Taal"),
            Self::Update => "Update",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OfferedApp {
    pub app: AppId,
    pub title: Translated,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    App(OfferedApp),
    Setting(Setting),
}

const TITLE: Translated = Translated { english: "System", dutch: "Systeem" };
const HINT: Translated = Translated {
    english: "wheel: choose   click or long: open or change   yellow: back",
    dutch: "wiel: kiezen   klik of lang: openen/wijzigen   geel: terug",
};
const BRIGHTNESS_HINT: Translated = Translated {
    english: "wheel: brighter or dimmer   long: done   yellow: cancel",
    dutch: "wiel: feller of zwakker   lang: klaar   geel: annuleren",
};

fn backlight_label(duration: BacklightDuration, language: Language) -> &'static str {
    match duration {
        BacklightDuration::FiveSeconds => "5 s",
        BacklightDuration::TenSeconds => "10 s",
        BacklightDuration::ThirtySeconds => "30 s",
        BacklightDuration::Always => language.pick("always", "altijd"),
    }
}

fn current_if(is_current: bool) -> Current {
    if is_current {
        Current::Yes
    } else {
        Current::No
    }
}

fn reading_lamp_label(lamp: ReadingLamp, language: Language) -> String {
    match lamp {
        ReadingLamp::Off => language.pick("off", "uit").into(),
        lamp => format!("{}%", lamp.level().as_percent()),
    }
}

fn look_label(look: Look, language: Language) -> &'static str {
    match look {
        Look::Full => language.pick("full", "volledig"),
        Look::Minimal => language.pick("minimal", "minimaal"),
    }
}

fn white_on_black_label(when: WhiteOnBlack, language: Language) -> &'static str {
    match when {
        WhiteOnBlack::Never => language.pick("never", "nooit"),
        WhiteOnBlack::AtNight => language.pick("night", "nacht"),
        WhiteOnBlack::Always => language.pick("always", "altijd"),
    }
}

/// The progress in steps of ten, because each new label refreshes the screen.
fn update_label(state: &UpdateState, language: Language) -> String {
    match state {
        UpdateState::NotAsked => language.pick("check", "controleren").into(),
        UpdateState::Checking => language.pick("checking", "zoekt").into(),
        UpdateState::UpToDate => language.pick("up to date", "actueel").into(),
        UpdateState::Available => language.pick("install", "installeren").into(),
        UpdateState::NotNow => language.pick("not now", "niet nu").into(),
        UpdateState::Installing { percent } => format!("{}%", percent / 10 * 10),
        UpdateState::Restarting => language.pick("restarting", "herstart").into(),
        UpdateState::Failed(_) => language.pick("failed", "mislukt").into(),
    }
}

pub struct SystemScreen {
    foreground: Foreground,
    settings: Settings,
    update: FirmwareUpdate,
    version: &'static str,
    offered: Vec<OfferedApp>,
    chosen_row: usize,
    /// While the wheel turns the brightness, the one to put back.
    brightness_to_put_back: Option<BacklightBrightness>,
}

impl SystemScreen {
    pub fn new(foreground: Foreground, settings: Settings, update: FirmwareUpdate, version: &'static str, offered: Vec<OfferedApp>) -> Self {
        Self { foreground, settings, update, version, offered, chosen_row: 0, brightness_to_put_back: None }
    }

    fn rows(&self) -> Vec<Row> {
        self.offered.iter().map(|&app| Row::App(app)).chain(Setting::ALL.map(Row::Setting)).collect()
    }

    fn mark(&self, row: Row) -> Mark {
        if self.rows().get(self.chosen_row) == Some(&row) {
            Mark::Chosen
        } else {
            Mark::Plain
        }
    }

    fn choices(&self, setting: Setting, language: Language) -> Vec<Choice> {
        match setting {
            Setting::Backlight => {
                let current = self.settings.backlight();
                BacklightDuration::ALL.map(|d| Choice { label: backlight_label(d, language).into(), current: current_if(d == current) }).into()
            }
            Setting::Brightness => {
                let brightness = self.settings.backlight_brightness();
                let label = if self.brightness_to_put_back.is_some() { format!("[{brightness}]") } else { brightness.to_string() };
                vec![Choice { label, current: Current::Yes }]
            }
            Setting::ReadingLamp => {
                let current = self.settings.reading_lamp();
                ReadingLamp::ALL.map(|lamp| Choice { label: reading_lamp_label(lamp, language), current: current_if(lamp == current) }).into()
            }
            Setting::Look => vec![Choice { label: look_label(self.settings.look(), language).into(), current: Current::Yes }],
            Setting::WhiteOnBlack => vec![Choice { label: white_on_black_label(self.settings.white_on_black(), language).into(), current: Current::Yes }],
            Setting::Language => vec![Choice { label: language.own_name().into(), current: Current::Yes }],
            Setting::Update => vec![Choice { label: update_label(&self.update.state(), language), current: Current::Yes }],
        }
    }

    fn on_brightness_input(&mut self, to_put_back: BacklightBrightness, input: Input) {
        match input {
            Input::Turn(detents) => self.settings.try_backlight_brightness(self.settings.backlight_brightness().turned_by(detents)),
            Input::Press(Button::Long) => {
                self.brightness_to_put_back = None;
                self.settings.keep();
            }
            Input::Press(Button::Yellow) => {
                self.brightness_to_put_back = None;
                self.settings.try_backlight_brightness(to_put_back);
            }
            Input::HoldYellowAndLong => {}
        }
    }
}

impl Screen for SystemScreen {
    type UiState = SystemUiState;

    fn ui_state(&self, language: Language) -> SystemUiState {
        SystemUiState {
            language,
            title: TITLE.to(language),
            version: self.version,
            apps: self.offered.iter().map(|&offered| AppRow { title: offered.title.to(language), mark: self.mark(Row::App(offered)) }).collect(),
            settings: Setting::ALL
                .map(|setting| SettingRow { name: setting.name(language), mark: self.mark(Row::Setting(setting)), choices: self.choices(setting, language) })
                .into(),
            hint: if self.brightness_to_put_back.is_some() { BRIGHTNESS_HINT.to(language) } else { HINT.to(language) },
        }
    }

    fn entered(&mut self) {
        let origin = self.foreground.before_system();
        self.chosen_row = self.rows().iter().position(|row| matches!(row, Row::App(offered) if offered.app == origin)).unwrap_or(0);
    }

    fn left(&mut self) {
        self.update.forget_answer();
        if self.brightness_to_put_back.take().is_some() {
            self.settings.keep();
        }
    }

    fn version(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        update_label(&self.update.state(), Language::English).hash(&mut hasher);
        hasher.finish()
    }

    fn on_input(&mut self, input: Input) {
        if let Some(to_put_back) = self.brightness_to_put_back {
            self.on_brightness_input(to_put_back, input);
            return;
        }
        match input {
            Input::Turn(detents) => {
                self.chosen_row = (self.chosen_row as i64 + i64::from(detents)).rem_euclid(self.rows().len() as i64) as usize;
            }
            Input::Press(Button::Long) => match self.rows().get(self.chosen_row) {
                Some(Row::App(offered)) => self.foreground.bring_to_front(offered.app),
                Some(Row::Setting(Setting::Backlight)) => self.settings.choose_next_backlight(),
                Some(Row::Setting(Setting::Brightness)) => self.brightness_to_put_back = Some(self.settings.backlight_brightness()),
                Some(Row::Setting(Setting::ReadingLamp)) => self.settings.choose_next_reading_lamp(),
                Some(Row::Setting(Setting::Look)) => self.settings.choose_next_look(),
                Some(Row::Setting(Setting::WhiteOnBlack)) => self.settings.choose_next_white_on_black(),
                Some(Row::Setting(Setting::Language)) => self.settings.choose_next_language(),
                Some(Row::Setting(Setting::Update)) => self.update.ask_for_next_step(),
                None => {}
            },
            Input::Press(Button::Yellow) => self.foreground.close_system(),
            Input::HoldYellowAndLong => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use domain_testing::settings::StubSettingsStore;

    use super::*;
    use crate::app_screen::Describe;

    const ALARM: OfferedApp = OfferedApp { app: AppId::new("alarm"), title: Translated::same_in_all("Alarm clock") };
    const WEATHER: OfferedApp = OfferedApp { app: AppId::new("weather"), title: Translated::same_in_all("Weather") };
    const RADAR: OfferedApp = OfferedApp { app: AppId::new("radar"), title: Translated::same_in_all("Radar") };
    const OFFERED: [OfferedApp; 3] = [ALARM, WEATHER, RADAR];

    fn opened_from(app: OfferedApp) -> (SystemScreen, Foreground, Settings) {
        let foreground = Foreground::new(app.app);
        let settings = Settings::load(Box::new(StubSettingsStore));
        foreground.open_system();
        let mut screen = SystemScreen::new(foreground.clone(), settings.clone(), FirmwareUpdate::default(), "2026.9.0", OFFERED.into());
        Screen::entered(&mut screen);
        (screen, foreground, settings)
    }

    fn input(screen: &mut SystemScreen, input: Input) {
        Screen::on_input(screen, input);
    }

    fn names_on_chosen_rows(state: &SystemUiState) -> Vec<&'static str> {
        let apps = state.apps.iter().filter(|app| app.mark == Mark::Chosen).map(|app| app.title);
        apps.chain(state.settings.iter().filter(|setting| setting.mark == Mark::Chosen).map(|setting| setting.name)).collect()
    }

    fn turn_to(screen: &mut SystemScreen, name: &str) {
        for _ in 0..screen.rows().len() {
            if names_on_chosen_rows(&screen.ui_state(Language::English)) == [name] {
                return;
            }
            input(screen, Input::Turn(1));
        }
        panic!("no row {name}");
    }

    fn current(setting: &SettingRow) -> Vec<&str> {
        setting.choices.iter().filter(|choice| choice.current == Current::Yes).map(|choice| choice.label.as_str()).collect()
    }

    #[test]
    fn the_app_it_was_opened_from_is_chosen_first() {
        let (screen, _, _) = opened_from(RADAR);
        assert_eq!(names_on_chosen_rows(&screen.ui_state(Language::English)), ["Radar"]);
    }

    #[test]
    fn pressing_on_an_app_brings_it_to_the_front() {
        let (mut screen, foreground, _) = opened_from(WEATHER);
        turn_to(&mut screen, "Radar");
        input(&mut screen, Input::Press(Button::Long));
        assert_eq!(foreground.app(), RADAR.app);
    }

    #[test]
    fn pressing_on_a_setting_changes_it_and_stays_in_the_system_app() {
        let (mut screen, foreground, settings) = opened_from(WEATHER);
        turn_to(&mut screen, "Backlight");
        input(&mut screen, Input::Press(Button::Long));
        assert_eq!(settings.backlight(), BacklightDuration::ThirtySeconds);
        turn_to(&mut screen, "Reading lamp");
        input(&mut screen, Input::Press(Button::Long));
        assert_eq!(settings.reading_lamp(), ReadingLamp::TenPercent);
        turn_to(&mut screen, "Look");
        input(&mut screen, Input::Press(Button::Long));
        assert_eq!(settings.look(), Look::Minimal);
        assert_eq!(current(&screen.ui_state(Language::English).settings[3]), ["minimal"]);
        turn_to(&mut screen, "White on black");
        input(&mut screen, Input::Press(Button::Long));
        assert_eq!(settings.white_on_black(), WhiteOnBlack::AtNight);
        assert_eq!(current(&screen.ui_state(Language::English).settings[4]), ["night"]);
        assert_eq!(foreground.app(), AppId::SYSTEM);
    }

    #[test]
    fn the_wheel_turns_the_brightness_until_a_press_keeps_it_or_yellow_puts_it_back() {
        let (mut screen, foreground, settings) = opened_from(WEATHER);
        turn_to(&mut screen, "Brightness");
        input(&mut screen, Input::Press(Button::Long));
        input(&mut screen, Input::Turn(-35));
        assert_eq!(settings.backlight_brightness(), BacklightBrightness::tenths_of_percent(3), "seen at once");
        assert_eq!(current(&screen.ui_state(Language::English).settings[1]), ["[0.3%]"]);
        assert_eq!(screen.ui_state(Language::English).hint, BRIGHTNESS_HINT.to(Language::English));
        input(&mut screen, Input::Press(Button::Long));
        assert_eq!(current(&screen.ui_state(Language::English).settings[1]), ["0.3%"]);

        input(&mut screen, Input::Press(Button::Long));
        input(&mut screen, Input::Turn(200));
        assert_eq!(settings.backlight_brightness(), BacklightBrightness::percent(100));
        input(&mut screen, Input::Press(Button::Yellow));
        assert_eq!(settings.backlight_brightness(), BacklightBrightness::tenths_of_percent(3), "put back");
        assert_eq!(foreground.app(), AppId::SYSTEM);
    }

    #[test]
    fn a_press_asks_for_an_update_and_leaving_does_not_stop_it() {
        let foreground = Foreground::new(WEATHER.app);
        let update = FirmwareUpdate::default();
        let mut screen = SystemScreen::new(foreground, Settings::load(Box::new(StubSettingsStore)), update.clone(), "2026.9.0", OFFERED.into());
        turn_to(&mut screen, "Update");
        assert_eq!(current(&screen.ui_state(Language::English).settings[6]), ["check"]);
        input(&mut screen, Input::Press(Button::Long));
        assert_eq!(current(&screen.ui_state(Language::English).settings[6]), ["checking"]);
        Screen::left(&mut screen);
        assert_eq!(update.state(), UpdateState::Checking);
    }

    #[test]
    fn the_progress_of_an_update_moves_in_steps_of_ten() {
        let label = |percent| update_label(&UpdateState::Installing { percent }, Language::English);
        assert_eq!([0, 9, 10, 57, 100].map(label), ["0%", "0%", "10%", "50%", "100%"]);
    }

    #[test]
    fn the_yellow_button_goes_back_without_changing_anything() {
        let (mut screen, foreground, settings) = opened_from(RADAR);
        input(&mut screen, Input::Turn(1));
        input(&mut screen, Input::Press(Button::Yellow));
        assert_eq!(foreground.app(), RADAR.app);
        assert_eq!(settings.backlight(), BacklightDuration::default());
    }

    #[test]
    fn every_app_offered_is_listed_then_the_settings() {
        let state = opened_from(WEATHER).0.ui_state(Language::English);
        assert_eq!(state.apps.iter().map(|app| app.title).collect::<Vec<_>>(), ["Alarm clock", "Weather", "Radar"]);
        assert_eq!(state.settings.iter().map(|setting| setting.name).collect::<Vec<_>>(), ["Backlight", "Brightness", "Reading lamp", "Look", "White on black", "Language", "Update"]);
    }

    #[test]
    fn the_version_is_shown() {
        assert_eq!(opened_from(WEATHER).0.ui_state(Language::English).version, "2026.9.0");
    }

    #[test]
    fn the_chosen_row_goes_through_the_apps_then_the_settings_and_wraps_around_both_ways() {
        let (mut screen, _, _) = opened_from(ALARM);
        let mut seen = Vec::new();
        for _ in 0..10 {
            input(&mut screen, Input::Turn(1));
            seen.extend(names_on_chosen_rows(&screen.ui_state(Language::English)));
        }
        assert_eq!(seen, ["Weather", "Radar", "Backlight", "Brightness", "Reading lamp", "Look", "White on black", "Language", "Update", "Alarm clock"]);
        input(&mut screen, Input::Turn(-1));
        assert_eq!(names_on_chosen_rows(&screen.ui_state(Language::English)), ["Update"]);
    }

    #[test]
    fn each_setting_lists_its_values_the_current_one_marked() {
        let (mut screen, _, _) = opened_from(WEATHER);
        turn_to(&mut screen, "Reading lamp");
        input(&mut screen, Input::Press(Button::Long));
        let state = screen.ui_state(Language::English);
        let labels = |setting: &SettingRow| setting.choices.iter().map(|choice| choice.label.clone()).collect::<Vec<_>>();
        let [backlight, brightness, lamp, look, ..] = &state.settings[..] else { panic!("{state:?}") };
        assert_eq!(labels(backlight), ["5 s", "10 s", "30 s", "always"]);
        assert_eq!(current(backlight), ["10 s"]);
        assert_eq!(labels(brightness), ["20%"]);
        assert_eq!(labels(lamp), ["off", "10%", "30%", "50%", "100%"]);
        assert_eq!(current(lamp), ["10%"]);
        assert_eq!(labels(look), ["full"]);
    }

    #[test]
    fn choosing_the_language_changes_the_screen_at_once_and_names_each_in_itself() {
        let (mut screen, _, settings) = opened_from(WEATHER);
        turn_to(&mut screen, "Language");
        assert_eq!(settings.language(), Language::English);
        input(&mut screen, Input::Press(Button::Long));
        assert_eq!(settings.language(), Language::Dutch);
        let shown = screen.ui_state(settings.language()).describe().text();
        assert!(shown.contains(&"title Systeem".to_owned()), "{shown:?}");
        assert!(shown.contains(&"setting Schermlicht 10 s".to_owned()), "{shown:?}");
        assert!(shown.contains(&"setting Taal Nederlands *".to_owned()), "{shown:?}");
        input(&mut screen, Input::Press(Button::Long));
        assert_eq!(settings.language(), Language::English);
    }

    #[test]
    fn every_hint_fits_in_each_language() {
        let across = crate::text::chars_across(382, &crate::text::HINT);
        for hint in [HINT, BRIGHTNESS_HINT] {
            assert!(Language::ALL.iter().all(|&language| hint.to(language).chars().count() <= across), "{hint:?}");
        }
    }
}
