mod description;
mod drawing;
mod minimal_drawing;
mod ui_state;

use std::hash::{DefaultHasher, Hash, Hasher};

use domain::calendar::Weekday;
use domain::clock::Clock;
use domain::language::Language;
use domain::sound::Volume;
use domain::time::{LocalTime, TimeOfDay};
use forecast::day_weather;
use forecast::Weather;
use ui::calendar_names;
use ui::controls::{Button, Input};
use ui::mark::Mark;
use ui::Screen;

pub use ui_state::{AlarmUiState, ClockPage, SettingRow, SettingsPage};

use crate::domain::alarm_clock::{AlarmClock, AlarmState, Ringtone, SNOOZE};
use crate::domain::morning_update::MorningUpdate;
use crate::domain::wake_up_light::WakeUpLight;

const FIRST_TIME: Option<TimeOfDay> = TimeOfDay::new(7, 0);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Mode {
    Clock,
    Settings(SettingsStep),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Day(Weekday),
    Ringtone,
    AlarmVolume,
    UpdateVolume,
    WakeUpLight,
}

/// The state of the settings page: choosing a row, or setting the value on it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum SettingsStep {
    Choosing { row: Row },
    Hour { day: Weekday, time_to_put_back: Option<TimeOfDay> },
    Minute { day: Weekday, time_to_put_back: Option<TimeOfDay> },
    Ringtone { to_put_back: Ringtone },
    AlarmVolume { to_put_back: Volume },
    UpdateVolume { to_put_back: Volume },
    LightMinutes { to_put_back: WakeUpLight },
    LightBrightness { to_put_back: WakeUpLight },
}

pub struct AlarmScreen {
    alarm: AlarmClock,
    clock: Clock,
    weather: Weather,
    update: Option<MorningUpdate>,
    mode: Mode,
    hours_ahead: usize,
    /// The values to choose from, read when the choice opens.
    ringtones: Vec<Ringtone>,
}

impl AlarmScreen {
    pub fn new(alarm: AlarmClock, clock: Clock, weather: Weather) -> Self {
        Self { alarm, clock, weather, update: None, mode: Mode::Clock, hours_ahead: 0, ringtones: Vec::new() }
    }

    pub(crate) fn with_morning_update(self, update: Option<MorningUpdate>) -> Self {
        Self { update, ..self }
    }

    fn speaks(&self) -> bool {
        self.update.as_ref().is_some_and(MorningUpdate::is_playing)
    }

    fn clock_page(&self, language: Language) -> ClockPage {
        let now = self.clock.now();
        let forecast = self.weather.report().forecast;
        let (today, hours) = match (&forecast, now) {
            (Some(forecast), Some(now)) => (
                forecast.day(now.date).cloned(),
                forecast.hours_from(now).skip(self.hours_ahead).take(day_weather::HOURS_SHOWN).cloned().collect(),
            ),
            _ => (None, Vec::new()),
        };
        let hint = match self.alarm.state() {
            AlarmState::Ringing => match language {
                Language::English => format!("long: snooze {} min   hold yellow and long: stop", SNOOZE.as_secs() / 60),
                Language::Dutch => format!("lang: sluimeren {} min   geel en lang vasthouden: stop", SNOOZE.as_secs() / 60),
            },
            AlarmState::Snoozed { .. } => language.pick("hold yellow and long: stop", "geel en lang vasthouden: stop").into(),
            AlarmState::Waiting { .. } if self.speaks() => language.pick("yellow or long: stop the morning update", "geel of lang: ochtendbericht stoppen").into(),
            AlarmState::Waiting { .. } => language.pick("yellow: alarm on/off   long: settings   wheel: hours", "geel: wekker aan/uit   lang: instellingen   wiel: uren").into(),
        };
        ClockPage {
            date: now.map_or_else(|| language.pick("The time is not known yet", "De tijd is nog niet bekend").into(), |now| long_date(&now, language)),
            time: now.map(|now| now.time_of_day),
            today,
            hours,
            alarm: self.alarm_line(now, language),
            short_alarm: self.short_alarm_line(now, language),
            hint,
        }
    }

    fn alarm_line(&self, now: Option<LocalTime>, language: Language) -> String {
        match self.alarm.state() {
            AlarmState::Ringing => language.pick("Good morning!", "Goedemorgen!").into(),
            AlarmState::Snoozed { until } => format!("{} {}", language.pick("Snoozing until", "Sluimert tot"), clock_time(until.time_of_day)),
            AlarmState::Waiting { .. } if !self.alarm.schedule().enabled => language.pick("Alarm off", "Wekker uit").into(),
            AlarmState::Waiting { next: Some(next) } => match now {
                Some(now) => match language {
                    Language::English => format!("Alarm {} at {}", day_from(now, next, language), clock_time(next.time_of_day)),
                    Language::Dutch => format!("Wekker {} om {}", day_from(now, next, language), clock_time(next.time_of_day)),
                },
                None => format!("{} {}", language.pick("Alarm at", "Wekker om"), clock_time(next.time_of_day)),
            },
            AlarmState::Waiting { next: None } if now.is_none() => language.pick("Alarm on", "Wekker aan").into(),
            AlarmState::Waiting { next: None } => language.pick("No wake-up time set", "Geen wektijd ingesteld").into(),
        }
    }

    fn short_alarm_line(&self, now: Option<LocalTime>, language: Language) -> Option<String> {
        match self.alarm.state() {
            AlarmState::Ringing => Some(language.pick("GOOD MORNING", "GOEDEMORGEN").into()),
            AlarmState::Snoozed { until } => Some(format!("{} {}", language.pick("SNOOZE", "SLUIMEREN"), clock_time(until.time_of_day))),
            AlarmState::Waiting { next: Some(next) } if self.alarm.schedule().enabled => {
                let day = now.map(|now| day_from(now, next, language).to_uppercase()).unwrap_or_default();
                Some(format!("{} {day}", clock_time(next.time_of_day)).trim_end().into())
            }
            AlarmState::Waiting { .. } => None,
        }
    }

    fn settings_page(&self, step: &SettingsStep, language: Language) -> SettingsPage {
        let enabled = if self.alarm.schedule().enabled { language.pick("on", "aan") } else { language.pick("off", "uit") };
        let chosen_row = match step {
            SettingsStep::Choosing { row } => *row,
            SettingsStep::Hour { day, .. } | SettingsStep::Minute { day, .. } => Row::Day(*day),
            SettingsStep::Ringtone { .. } => Row::Ringtone,
            SettingsStep::AlarmVolume { .. } => Row::AlarmVolume,
            SettingsStep::UpdateVolume { .. } => Row::UpdateVolume,
            SettingsStep::LightMinutes { .. } | SettingsStep::LightBrightness { .. } => Row::WakeUpLight,
        };
        let mark = |row: Row| if row == chosen_row { Mark::Chosen } else { Mark::Plain };
        let days = Weekday::ALL.map(|day| {
            let field = match step {
                SettingsStep::Hour { day: editing, .. } if *editing == day => Some(Field::Hour),
                SettingsStep::Minute { day: editing, .. } if *editing == day => Some(Field::Minute),
                _ => None,
            };
            SettingRow { name: calendar_names::weekday(day, language), value: wake_up_time(self.time_on(day), field, language), mark: mark(Row::Day(day)) }
        });
        let ringtone = self.alarm.ringtone();
        let ringtone = match step {
            SettingsStep::Ringtone { .. } => format!("[{}]", ringtone_name(&ringtone, language)),
            _ => ringtone_name(&ringtone, language).into(),
        };
        let light_field = match step {
            SettingsStep::LightMinutes { .. } => Some(LightField::Minutes),
            SettingsStep::LightBrightness { .. } => Some(LightField::Brightness),
            _ => None,
        };
        let hint = match step {
            SettingsStep::Choosing { .. } => language.pick("wheel: day, sound or light   long: set   yellow: back", "wiel: dag, geluid of licht   lang: instellen   geel: terug"),
            SettingsStep::Hour { .. } => language.pick("wheel: hour, past 23 is off   long: minutes   yellow: cancel", "wiel: uur, na 23 is uit   lang: minuten   geel: annuleren"),
            SettingsStep::Minute { .. } => language.pick("wheel: minutes   long: done   yellow: cancel", "wiel: minuten   lang: klaar   geel: annuleren"),
            SettingsStep::Ringtone { .. } => language.pick("wheel: ringtone, playing softly   long: done   yellow: cancel", "wiel: geluid, speelt zacht   lang: klaar   geel: annuleren"),
            SettingsStep::AlarmVolume { .. } | SettingsStep::UpdateVolume { .. } => language.pick("wheel: volume, playing   long: done   yellow: cancel", "wiel: volume, speelt mee   lang: klaar   geel: annuleren"),
            SettingsStep::LightMinutes { .. } => language.pick("wheel: minutes, 0 is off   long: brightness   yellow: cancel", "wiel: minuten, 0 is uit   lang: helderheid   geel: annuleren"),
            SettingsStep::LightBrightness { .. } => language.pick("wheel: brightness at the alarm   long: done   yellow: cancel", "wiel: helderheid bij de wekker   lang: klaar   geel: annuleren"),
        };
        SettingsPage {
            title: format!("{} {enabled})", language.pick("Alarm settings (alarm", "Wekkerinstellingen (wekker")),
            days,
            ringtone: SettingRow { name: language.pick("Ringtone", "Wekkergeluid"), value: ringtone, mark: mark(Row::Ringtone) },
            alarm_volume: SettingRow {
                name: language.pick("Alarm volume", "Wekkervolume"),
                value: volume(self.alarm.volume(), matches!(step, SettingsStep::AlarmVolume { .. })),
                mark: mark(Row::AlarmVolume),
            },
            update_volume: self.update.as_ref().map(|update| SettingRow {
                name: language.pick("Update volume", "Berichtvolume"),
                value: volume(update.volume(), matches!(step, SettingsStep::UpdateVolume { .. })),
                mark: mark(Row::UpdateVolume),
            }),
            wake_up_light: SettingRow {
                name: language.pick("Wake-up light", "Wekkerlicht"),
                value: wake_up_light(self.alarm.wake_up_light(), light_field, language),
                mark: mark(Row::WakeUpLight),
            },
            hint,
        }
    }

    fn time_on(&self, day: Weekday) -> Option<TimeOfDay> {
        self.alarm.schedule().time_on(day)
    }

    fn rows(&self) -> Vec<Row> {
        let mut rows: Vec<Row> = Weekday::ALL.into_iter().map(Row::Day).collect();
        rows.extend([Row::Ringtone, Row::AlarmVolume]);
        rows.extend(self.update.is_some().then_some(Row::UpdateVolume));
        rows.push(Row::WakeUpLight);
        rows
    }

    fn turn_row(&mut self, from: Row, detents: i32) {
        let rows = self.rows();
        let at = rows.iter().position(|row| *row == from).unwrap_or(0) as i64;
        let turned = (at + i64::from(detents)).rem_euclid(rows.len() as i64);
        self.mode = Self::choosing(rows.get(turned as usize).copied().unwrap_or(from));
    }

    fn choosing(row: Row) -> Mode {
        Mode::Settings(SettingsStep::Choosing { row })
    }

    fn days_row_of(day: Weekday) -> Mode {
        Self::choosing(Row::Day(day))
    }

    /// While the alarm rings or snoozes, every other input is ignored, so that a person who
    /// is half asleep cannot turn the alarm off by mistake.
    fn on_clock_input(&mut self, input: Input) {
        match (self.alarm.state(), input) {
            (AlarmState::Ringing | AlarmState::Snoozed { .. }, Input::HoldYellowAndLong) => self.alarm.stop(),
            (AlarmState::Ringing, Input::Press(Button::Long)) => self.alarm.snooze(),
            (AlarmState::Ringing | AlarmState::Snoozed { .. }, _) => {}
            (AlarmState::Waiting { .. }, Input::Press(Button::Yellow)) => self.alarm.switch_on_or_off(),
            (AlarmState::Waiting { .. }, Input::Press(Button::Long)) => {
                let today = self.clock.now().map_or(Weekday::Monday, |now| now.date.weekday());
                self.mode = Self::days_row_of(today);
            }
            (AlarmState::Waiting { .. }, Input::Turn(detents)) => self.scroll_hours(detents),
            (AlarmState::Waiting { .. }, _) => {}
        }
    }

    fn on_settings_input(&mut self, step: SettingsStep, input: Input) {
        match (step, input) {
            (_, Input::HoldYellowAndLong) => {}
            (SettingsStep::Choosing { row }, Input::Turn(detents)) => self.turn_row(row, detents),
            (SettingsStep::Choosing { row: Row::Ringtone }, Input::Press(Button::Long)) => self.choose_ringtone(),
            (SettingsStep::Choosing { row: Row::AlarmVolume }, Input::Press(Button::Long)) => {
                self.mode = Mode::Settings(SettingsStep::AlarmVolume { to_put_back: self.alarm.volume() });
                self.alarm.preview_volume();
            }
            (SettingsStep::Choosing { row: Row::UpdateVolume }, Input::Press(Button::Long)) => {
                if let Some(update) = &self.update {
                    self.mode = Mode::Settings(SettingsStep::UpdateVolume { to_put_back: update.volume() });
                    update.preview();
                }
            }
            (SettingsStep::Choosing { row: Row::WakeUpLight }, Input::Press(Button::Long)) => {
                self.mode = Mode::Settings(SettingsStep::LightMinutes { to_put_back: self.alarm.wake_up_light() });
            }
            (SettingsStep::Choosing { row: Row::Day(day) }, Input::Press(Button::Long)) => {
                let time_to_put_back = self.time_on(day);
                if time_to_put_back.is_none() {
                    self.alarm.set_time_on(day, FIRST_TIME);
                }
                self.mode = Mode::Settings(SettingsStep::Hour { day, time_to_put_back });
            }
            (SettingsStep::Choosing { .. }, Input::Press(Button::Yellow)) => self.mode = Mode::Clock,
            (SettingsStep::Hour { day, .. }, Input::Turn(detents)) => self.turn_hour(day, detents),
            (SettingsStep::Hour { day, time_to_put_back }, Input::Press(Button::Long)) if self.time_on(day).is_some() => {
                self.mode = Mode::Settings(SettingsStep::Minute { day, time_to_put_back });
            }
            (SettingsStep::Hour { day, .. }, Input::Press(Button::Long)) => self.mode = Self::days_row_of(day),
            (SettingsStep::Minute { day, .. }, Input::Turn(detents)) => self.turn_minute(day, detents),
            (SettingsStep::Minute { day, .. }, Input::Press(Button::Long)) => self.mode = Self::days_row_of(day),
            (
                SettingsStep::Hour { day, time_to_put_back } | SettingsStep::Minute { day, time_to_put_back },
                Input::Press(Button::Yellow),
            ) => {
                self.alarm.set_time_on(day, time_to_put_back);
                self.mode = Self::days_row_of(day);
            }
            (SettingsStep::Ringtone { .. }, Input::Turn(detents)) => self.turn_ringtone(detents),
            (SettingsStep::Ringtone { .. }, Input::Press(Button::Long)) => self.close_ringtone(),
            (SettingsStep::Ringtone { to_put_back }, Input::Press(Button::Yellow)) => {
                self.alarm.set_ringtone(to_put_back);
                self.close_ringtone();
            }
            (SettingsStep::AlarmVolume { .. }, Input::Turn(detents)) => self.alarm.set_volume(self.alarm.volume().louder_by(detents)),
            (SettingsStep::AlarmVolume { .. }, Input::Press(Button::Long)) => self.close_alarm_volume(),
            (SettingsStep::AlarmVolume { to_put_back }, Input::Press(Button::Yellow)) => {
                self.alarm.set_volume(to_put_back);
                self.close_alarm_volume();
            }
            (SettingsStep::UpdateVolume { .. }, Input::Turn(detents)) => {
                if let Some(update) = &self.update {
                    self.set_update_volume(update.volume().louder_by(detents));
                    update.preview();
                }
            }
            (SettingsStep::UpdateVolume { .. }, Input::Press(Button::Long)) => self.close_update_volume(),
            (SettingsStep::UpdateVolume { to_put_back }, Input::Press(Button::Yellow)) => {
                self.set_update_volume(to_put_back);
                self.close_update_volume();
            }
            (SettingsStep::LightMinutes { .. }, Input::Turn(detents)) => {
                self.alarm.set_wake_up_light(self.alarm.wake_up_light().longer_by(detents));
            }
            (SettingsStep::LightMinutes { to_put_back }, Input::Press(Button::Long)) if !self.alarm.wake_up_light().is_off() => {
                self.alarm.show_light();
                self.mode = Mode::Settings(SettingsStep::LightBrightness { to_put_back });
            }
            (SettingsStep::LightBrightness { .. }, Input::Turn(detents)) => {
                self.alarm.set_wake_up_light(self.alarm.wake_up_light().brighter_by(detents));
            }
            (SettingsStep::LightMinutes { .. } | SettingsStep::LightBrightness { .. }, Input::Press(Button::Long)) => self.close_light(),
            (
                SettingsStep::LightMinutes { to_put_back } | SettingsStep::LightBrightness { to_put_back },
                Input::Press(Button::Yellow),
            ) => {
                self.alarm.set_wake_up_light(to_put_back);
                self.close_light();
            }
        }
    }

    fn scroll_hours(&mut self, detents: i32) {
        let known = match (self.weather.report().forecast, self.clock.now()) {
            (Some(forecast), Some(now)) => forecast.hours_from(now).count(),
            _ => 0,
        };
        let last = known.saturating_sub(day_weather::HOURS_SHOWN) as i64;
        let ahead = self.hours_ahead as i64 + i64::from(detents);
        self.hours_ahead = usize::try_from(ahead.clamp(0, last)).unwrap_or(0);
    }

    fn turn_hour(&self, day: Weekday, detents: i32) {
        let time = self.time_on(day);
        let position = time.map_or(0, |t| i32::from(t.hour()) + 1);
        let turned = (position + detents).rem_euclid(25);
        let minute = time.map_or(0, TimeOfDay::minute);
        let hour = u8::try_from(turned - 1).ok();
        self.alarm.set_time_on(day, hour.and_then(|hour| TimeOfDay::new(hour, minute)));
    }

    fn choose_ringtone(&mut self) {
        self.ringtones = self.alarm.ringtones();
        self.mode = Mode::Settings(SettingsStep::Ringtone { to_put_back: self.alarm.ringtone() });
        self.alarm.preview();
    }

    fn turn_ringtone(&self, detents: i32) {
        let current = self.alarm.ringtone();
        let at = self.ringtones.iter().position(|ringtone| *ringtone == current).unwrap_or(0) as i64;
        let turned = (at + i64::from(detents)).rem_euclid(self.ringtones.len().max(1) as i64);
        if let Some(ringtone) = self.ringtones.get(turned as usize) {
            self.alarm.set_ringtone(ringtone.clone());
        }
    }

    fn close_ringtone(&mut self) {
        self.alarm.end_preview();
        self.mode = Self::choosing(Row::Ringtone);
    }

    fn close_alarm_volume(&mut self) {
        self.alarm.end_preview();
        self.mode = Self::choosing(Row::AlarmVolume);
    }

    fn set_update_volume(&self, volume: Volume) {
        if let Some(update) = &self.update {
            update.turn_to(volume);
            self.alarm.set_update_volume(volume);
        }
    }

    fn close_update_volume(&mut self) {
        self.silence_update_preview();
        self.mode = Self::choosing(Row::UpdateVolume);
    }

    fn sets_update_volume(&self) -> bool {
        matches!(self.mode, Mode::Settings(SettingsStep::UpdateVolume { .. }))
    }

    fn silence_update_preview(&self) {
        if let (true, Some(update)) = (self.sets_update_volume(), &self.update) {
            update.silence();
        }
    }

    fn close_light(&mut self) {
        self.alarm.stop_showing_light();
        self.mode = Self::choosing(Row::WakeUpLight);
    }

    fn turn_minute(&self, day: Weekday, detents: i32) {
        if let Some(time) = self.time_on(day) {
            let minute = (i32::from(time.minute()) + detents).rem_euclid(60);
            self.alarm.set_time_on(day, u8::try_from(minute).ok().and_then(|minute| TimeOfDay::new(time.hour(), minute)));
        }
    }
}

impl Screen for AlarmScreen {
    type UiState = AlarmUiState;

    fn ui_state(&self, language: Language) -> AlarmUiState {
        match &self.mode {
            Mode::Clock => AlarmUiState::Clock(self.clock_page(language)),
            Mode::Settings(step) => AlarmUiState::Settings(Box::new(self.settings_page(step, language))),
        }
    }

    fn entered(&mut self) {
        self.mode = Mode::Clock;
        self.hours_ahead = 0;
    }

    fn left(&mut self) {
        self.silence_update_preview();
        self.alarm.end_preview();
        self.alarm.stop_showing_light();
    }

    fn version(&self) -> u64 {
        let minute = self.clock.now().map_or(0, |now| now.seconds_since_epoch().div_euclid(60));
        let mut hasher = DefaultHasher::new();
        (self.alarm.revision(), self.weather.report().revision, minute, self.speaks()).hash(&mut hasher);
        hasher.finish()
    }

    fn on_input(&mut self, input: Input) {
        if !matches!(self.alarm.state(), AlarmState::Waiting { .. }) {
            self.mode = Mode::Clock;
        } else if let (true, Some(update), Input::Press(Button::Yellow | Button::Long)) = (self.speaks() && !self.sets_update_volume(), &self.update, input) {
            update.silence();
            return;
        }
        match self.mode.clone() {
            Mode::Clock => self.on_clock_input(input),
            Mode::Settings(step) => self.on_settings_input(step, input),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Hour,
    Minute,
}

fn wake_up_time(time: Option<TimeOfDay>, field: Option<Field>, language: Language) -> String {
    match (time, field) {
        (None, Some(Field::Hour)) => language.pick("[off]", "[uit]").into(),
        (None, _) => language.pick("off", "uit").into(),
        (Some(time), Some(Field::Hour)) => format!("[{:02}]:{:02}", time.hour(), time.minute()),
        (Some(time), Some(Field::Minute)) => format!("{:02}:[{:02}]", time.hour(), time.minute()),
        (Some(time), None) => clock_time(time),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LightField {
    Minutes,
    Brightness,
}

fn wake_up_light(light: WakeUpLight, field: Option<LightField>, language: Language) -> String {
    let (minutes, brightness) = (light.minutes(), light.brightness_percent());
    match field {
        Some(LightField::Minutes) if light.is_off() => language.pick("[off]", "[uit]").into(),
        _ if light.is_off() => language.pick("off", "uit").into(),
        Some(LightField::Minutes) => format!("[{minutes} min], {brightness}%"),
        Some(LightField::Brightness) => format!("{minutes} min, [{brightness}%]"),
        None => format!("{minutes} min, {brightness}%"),
    }
}

fn volume(volume: Volume, being_set: bool) -> String {
    let percent = volume.as_percent();
    if being_set { format!("[{percent}%]") } else { format!("{percent}%") }
}

fn ringtone_name(ringtone: &Ringtone, language: Language) -> &str {
    match ringtone {
        Ringtone::Chime => language.pick("Chime", "Bel"),
        Ringtone::Recorded(name) => sound_files::title(name),
    }
}

fn clock_time(time: TimeOfDay) -> String {
    format!("{:02}:{:02}", time.hour(), time.minute())
}

fn long_date(now: &LocalTime, language: Language) -> String {
    let date = now.date;
    let month = calendar_names::month(date.month(), language).unwrap_or_default();
    format!("{} {} {month}", calendar_names::weekday(date.weekday(), language), date.day())
}

fn day_from(now: LocalTime, then: LocalTime, language: Language) -> String {
    match then.date.days_since_epoch() - now.date.days_since_epoch() {
        0 => language.pick("today", "vandaag").into(),
        1 => language.pick("tomorrow", "morgen").into(),
        _ => calendar_names::weekday_in_sentence(then.date.weekday(), language),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    use domain::apps::Foreground;
    use domain::calendar::Date;
    use domain::clock::TimeKeeper;
    use domain::fetch::Unavailable;
    use domain::lighting::Level;
    use domain::place::{CompassPoint, Place};
    use domain::time::{LocalTime, UtcTime};
    use domain_testing::place::{paris, StubPlace};
    use domain_testing::time::FakeTimeKeeper;
    use forecast::{
        DayForecast, Degrees, Forecast, ForecastSource, Hectopascals, HourForecast, KilometresPerHour, Millimetres, Percent, Sky,
        Today, Wind,
    };
    use ui::Describe;

    use super::*;
    use crate::domain::alarm_clock::{AlarmSettings, AlarmSettingsStore, Ringer};
    use crate::domain::morning_update::{UpdatePlayer, UpdateSource};

    struct StubAlarmSettingsStore;
    impl AlarmSettingsStore for StubAlarmSettingsStore {
        fn load(&mut self) -> Option<AlarmSettings> {
            None
        }
        fn save(&mut self, _: &AlarmSettings) {}
    }

    #[derive(Clone, Default)]
    struct StubRinger(Arc<Mutex<Option<Ringtone>>>);
    impl Ringer for StubRinger {
        fn recordings(&self) -> Vec<String> {
            vec!["Zen.mp3".into(), "Lost Ark.mp3".into()]
        }
        fn ring(&mut self, ringtone: &Ringtone, _: Volume) {
            *self.0.lock().unwrap() = Some(ringtone.clone());
        }
        fn silence(&mut self) {
            *self.0.lock().unwrap() = None;
        }
    }

    impl StubRinger {
        fn playing(&self) -> Option<Ringtone> {
            self.0.lock().unwrap().clone()
        }
    }

    fn zen() -> Ringtone {
        Ringtone::Recorded("Zen.mp3".into())
    }

    fn lost_ark() -> Ringtone {
        Ringtone::Recorded("Lost Ark.mp3".into())
    }

    struct StubForecastSource;
    impl ForecastSource for StubForecastSource {
        fn fetch(&mut self, _: &Place) -> Result<Forecast, Unavailable> {
            let saturday = Date::new(2026, 9, 26).unwrap();
            let six = LocalTime { date: saturday, time_of_day: TimeOfDay::new(6, 0).unwrap(), second: 0 }.seconds_since_epoch();
            let hours = (0..24)
                .map(|n| HourForecast {
                    start: LocalTime::from_seconds_since_epoch(six + n * 3600),
                    sky: Sky::Rain,
                    temperature: Degrees(12),
                    rain_chance: Percent::new(80),
                    precipitation: Some(Millimetres::from_tenths(12)),
                })
                .collect();
            let week = vec![DayForecast {
                date: saturday,
                sky: Sky::Rain,
                low: Degrees(9),
                high: Degrees(14),
                rain_chance: Percent::new(90),
                sunrise: TimeOfDay::new(7, 41),
                sunset: TimeOfDay::new(19, 41),
            }];
            let today = Today {
                sky: Sky::Rain,
                now: Degrees(11),
                feels_like: Degrees(9),
                humidity: Percent::saturating(92),
                pressure: Hectopascals(1004),
                wind: Wind { speed: KilometresPerHour(24), from: CompassPoint::West },
            };
            Ok(Forecast { today, hours, week })
        }
    }

    /// Saturday 26 September 2026, 07:00 UTC.
    fn saturday_at_seven() -> UtcTime {
        UtcTime::from_unix_seconds(Date::new(2026, 9, 26).unwrap().days_since_epoch() * 86_400 + 7 * 3600)
    }

    struct Bench {
        screen: AlarmScreen,
        alarm: AlarmClock,
        clock: Clock,
        weather: Weather,
        keeper: FakeTimeKeeper,
        ringer: StubRinger,
    }

    impl Bench {
        fn new() -> Self {
            let keeper = FakeTimeKeeper::default();
            let clock = keeper.offline_clock();
            let ringer = StubRinger::default();
            let alarm = AlarmClock::new(Box::new(StubAlarmSettingsStore), Box::new(ringer.clone()), Foreground::new(crate::ID));
            let weather = Weather::new(Box::new(StubPlace::at(paris())), Box::new(StubForecastSource));
            let mut screen = AlarmScreen::new(alarm.clone(), clock.clone(), weather.clone());
            Screen::entered(&mut screen);
            let bench = Self { screen, alarm, clock, weather, keeper, ringer };
            bench.at(saturday_at_seven());
            bench
        }

        fn set_up_morning_update(&mut self, speech: &FakeSpeech) {
            let update = MorningUpdate::new(Box::new(DummyUpdateSource), Box::new(speech.clone()), Volume::percent(70));
            self.screen = AlarmScreen::new(self.alarm.clone(), self.clock.clone(), self.weather.clone()).with_morning_update(Some(update));
        }

        fn at(&self, time: UtcTime) {
            self.keeper.clone().set(time);
            self.clock.tick(std::time::Instant::now());
            if let Some(now) = self.clock.now() {
                self.alarm.tick(now);
            }
        }

        fn input(&mut self, input: Input) {
            Screen::on_input(&mut self.screen, input);
        }

        fn press(&mut self, control: Button) {
            self.input(Input::Press(control));
        }

        fn shows_clock(&self) -> bool {
            matches!(self.screen.ui_state(Language::English), AlarmUiState::Clock(_))
        }

        fn clock_page(&self) -> ClockPage {
            match self.screen.ui_state(Language::English) {
                AlarmUiState::Clock(page) => page,
                AlarmUiState::Settings(page) => panic!("the settings are shown: {page:?}"),
            }
        }

        fn settings_page(&self) -> SettingsPage {
            match self.screen.ui_state(Language::English) {
                AlarmUiState::Settings(page) => *page,
                AlarmUiState::Clock(page) => panic!("the clock is shown: {page:?}"),
            }
        }

        fn chosen_row(&self) -> &'static str {
            let chosen: Vec<&'static str> = self.setting_rows().filter(|row| row.mark == Mark::Chosen).map(|row| row.name).collect();
            let [row] = chosen[..] else { panic!("rows chosen: {chosen:?}") };
            row
        }

        fn value_of(&self, name: &str) -> String {
            self.setting_rows().find(|row| row.name == name).map(|row| row.value).unwrap()
        }

        fn setting_rows(&self) -> impl Iterator<Item = SettingRow> {
            let page = self.settings_page();
            page.rows().cloned().collect::<Vec<_>>().into_iter()
        }

        fn first_hour_shown(&self) -> Option<u8> {
            self.clock_page().hours.first().map(|hour| hour.start.time_of_day.hour())
        }
    }

    #[test]
    fn the_yellow_button_turns_the_alarm_on_and_off() {
        let mut bench = Bench::new();
        assert!(!bench.alarm.schedule().enabled);
        bench.press(Button::Yellow);
        assert!(bench.alarm.schedule().enabled);
        bench.press(Button::Yellow);
        assert!(!bench.alarm.schedule().enabled);
    }

    #[test]
    fn the_short_line_says_when_the_alarm_rings_only_if_it_will() {
        let mut bench = Bench::new();
        bench.press(Button::Yellow);
        assert_eq!(bench.clock_page().short_alarm, None, "no wake-up time");
        bench.press(Button::Long);
        bench.input(Input::Turn(1));
        for _ in 0..3 {
            bench.press(Button::Long);
        }
        bench.press(Button::Yellow);
        bench.at(saturday_at_seven());
        assert_eq!(bench.clock_page().short_alarm.as_deref(), Some("07:00 TOMORROW"));
        bench.press(Button::Yellow);
        assert_eq!(bench.clock_page().short_alarm, None, "turned off");
    }

    #[test]
    fn a_day_is_set_hour_then_minutes_starting_from_today() {
        let mut bench = Bench::new();
        bench.press(Button::Long);
        assert_eq!(bench.chosen_row(), "Saturday");
        bench.input(Input::Turn(1));
        bench.press(Button::Long);
        assert_eq!(bench.alarm.schedule().time_on(Weekday::Sunday), TimeOfDay::new(7, 0));
        bench.input(Input::Turn(2));
        bench.press(Button::Long);
        bench.input(Input::Turn(-13));
        bench.press(Button::Long);
        assert_eq!(bench.alarm.schedule().time_on(Weekday::Sunday), TimeOfDay::new(9, 47));
        assert_eq!(bench.chosen_row(), "Sunday");
        bench.press(Button::Yellow);
        assert!(bench.shows_clock());
        assert!(!bench.alarm.schedule().enabled, "going back is not switching on or off");
    }

    #[test]
    fn going_back_while_setting_a_day_puts_its_time_back() {
        let mut bench = Bench::new();
        bench.alarm.set_time_on(Weekday::Saturday, TimeOfDay::new(6, 30));
        bench.press(Button::Long);
        bench.press(Button::Long);
        bench.input(Input::Turn(3));
        bench.press(Button::Long);
        bench.input(Input::Turn(10));
        bench.press(Button::Yellow);
        assert_eq!(bench.alarm.schedule().time_on(Weekday::Saturday), TimeOfDay::new(6, 30));
        assert_eq!(bench.chosen_row(), "Saturday");

        bench.input(Input::Turn(1));
        bench.press(Button::Long);
        bench.press(Button::Yellow);
        assert_eq!(bench.alarm.schedule().time_on(Weekday::Sunday), None, "a day that had none has none again");
    }

    #[test]
    fn turning_the_hour_past_either_end_takes_the_day_off() {
        let mut bench = Bench::new();
        bench.press(Button::Long);
        bench.press(Button::Long);
        bench.input(Input::Turn(-8));
        assert_eq!(bench.alarm.schedule().time_on(Weekday::Saturday), None);
        bench.input(Input::Turn(-1));
        assert_eq!(bench.alarm.schedule().time_on(Weekday::Saturday), TimeOfDay::new(23, 0));
        bench.input(Input::Turn(1));
        bench.press(Button::Long);
        assert_eq!(bench.chosen_row(), "Saturday", "an off day has no minutes to set");
    }

    #[test]
    fn the_wheel_goes_round_the_ringtones_each_playing_softly_until_done() {
        let mut bench = Bench::new();
        bench.press(Button::Long);
        bench.input(Input::Turn(2));
        assert_eq!(bench.chosen_row(), "Ringtone", "after Sunday");
        bench.press(Button::Long);
        assert_eq!(bench.ringer.playing(), Some(Ringtone::Chime));
        bench.input(Input::Turn(-1));
        assert_eq!((bench.alarm.ringtone(), bench.ringer.playing()), (lost_ark(), Some(lost_ark())));
        bench.input(Input::Turn(2));
        assert_eq!(bench.alarm.ringtone(), zen());
        bench.press(Button::Long);
        assert_eq!((bench.alarm.ringtone(), bench.ringer.playing()), (zen(), None));
        assert_eq!(bench.chosen_row(), "Ringtone");
    }

    #[test]
    fn going_back_while_choosing_a_ringtone_puts_it_back() {
        let mut bench = Bench::new();
        bench.press(Button::Long);
        bench.input(Input::Turn(2));
        bench.press(Button::Long);
        bench.input(Input::Turn(1));
        bench.press(Button::Yellow);
        assert_eq!((bench.alarm.ringtone(), bench.ringer.playing()), (Ringtone::Chime, None));
    }

    #[test]
    fn leaving_the_app_while_choosing_a_ringtone_stops_it() {
        let mut bench = Bench::new();
        bench.press(Button::Long);
        bench.input(Input::Turn(2));
        bench.press(Button::Long);
        bench.input(Input::Turn(1));
        Screen::left(&mut bench.screen);
        assert_eq!((bench.alarm.ringtone(), bench.ringer.playing()), (zen(), None));
    }

    #[test]
    fn the_alarm_volume_is_set_while_the_ringtone_plays() {
        let mut bench = Bench::new();
        bench.press(Button::Long);
        bench.input(Input::Turn(3));
        assert_eq!((bench.chosen_row(), bench.value_of("Alarm volume")), ("Alarm volume", "100%".into()));
        bench.press(Button::Long);
        assert_eq!(bench.ringer.playing(), Some(Ringtone::Chime));
        bench.input(Input::Turn(-4));
        assert_eq!(bench.value_of("Alarm volume"), "[80%]");
        bench.press(Button::Long);
        assert_eq!((bench.alarm.volume(), bench.ringer.playing()), (Volume::percent(80), None));
        assert_eq!(bench.chosen_row(), "Alarm volume");

        bench.press(Button::Long);
        bench.input(Input::Turn(-4));
        bench.press(Button::Yellow);
        assert_eq!((bench.alarm.volume(), bench.ringer.playing()), (Volume::percent(80), None), "put back");
    }

    #[test]
    fn without_a_morning_update_there_is_no_volume_of_it() {
        let mut bench = Bench::new();
        bench.press(Button::Long);
        assert!(bench.setting_rows().all(|row| row.name != "Update volume"));
        bench.input(Input::Turn(4));
        assert_eq!(bench.chosen_row(), "Wake-up light");
    }

    #[test]
    fn the_update_volume_is_set_while_the_update_plays() {
        let mut bench = Bench::new();
        let mut speech = FakeSpeech::default();
        bench.set_up_morning_update(&speech);
        bench.press(Button::Long);
        bench.input(Input::Turn(4));
        assert_eq!((bench.chosen_row(), bench.value_of("Update volume")), ("Update volume", "70%".into()));
        bench.press(Button::Long);
        assert!(speech.is_playing());
        speech.silence();
        bench.input(Input::Turn(-5));
        assert!(speech.is_playing(), "it starts again if it has ended");
        assert_eq!(bench.value_of("Update volume"), "[45%]");
        bench.press(Button::Long);
        assert_eq!((bench.alarm.update_volume(), speech.is_playing()), (Some(Volume::percent(45)), false));
        assert_eq!(bench.chosen_row(), "Update volume");

        bench.press(Button::Long);
        bench.input(Input::Turn(1));
        bench.press(Button::Yellow);
        assert_eq!((bench.alarm.update_volume(), speech.is_playing()), (Some(Volume::percent(45)), false), "put back");
    }

    #[test]
    fn leaving_the_app_stops_the_update_only_if_its_volume_is_being_set() {
        let mut bench = Bench::new();
        let mut speech = FakeSpeech::default();
        bench.set_up_morning_update(&speech);
        speech.play();
        Screen::left(&mut bench.screen);
        assert!(speech.is_playing());
        speech.silence();
        bench.press(Button::Long);
        bench.input(Input::Turn(4));
        bench.press(Button::Long);
        Screen::left(&mut bench.screen);
        assert!(!speech.is_playing());
    }

    #[test]
    fn the_wake_up_light_is_set_minutes_then_brightness_which_it_shows() {
        let mut bench = Bench::new();
        bench.press(Button::Long);
        bench.input(Input::Turn(4));
        assert_eq!((bench.chosen_row(), bench.value_of("Wake-up light")), ("Wake-up light", "30 min, 100%".into()));
        bench.press(Button::Long);
        bench.input(Input::Turn(-2));
        assert_eq!(bench.value_of("Wake-up light"), "[20 min], 100%");
        assert_eq!(bench.alarm.light(), Level::OFF);
        bench.press(Button::Long);
        bench.input(Input::Turn(-3));
        assert_eq!(bench.value_of("Wake-up light"), "20 min, [70%]");
        assert_eq!(bench.alarm.light(), Level::percent(70));
        bench.press(Button::Long);
        assert_eq!(bench.value_of("Wake-up light"), "20 min, 70%");
        assert_eq!(bench.alarm.light(), Level::OFF);
        assert_eq!(bench.chosen_row(), "Wake-up light");
    }

    #[test]
    fn a_wake_up_light_turned_off_has_no_brightness_to_set() {
        let mut bench = Bench::new();
        bench.press(Button::Long);
        bench.input(Input::Turn(4));
        bench.press(Button::Long);
        bench.input(Input::Turn(-20));
        assert_eq!(bench.value_of("Wake-up light"), "[off]");
        bench.press(Button::Long);
        assert_eq!(bench.value_of("Wake-up light"), "off");
        assert!(bench.alarm.wake_up_light().is_off());
    }

    #[test]
    fn going_back_while_setting_the_wake_up_light_puts_it_back() {
        let mut bench = Bench::new();
        bench.press(Button::Long);
        bench.input(Input::Turn(4));
        bench.press(Button::Long);
        bench.input(Input::Turn(2));
        bench.press(Button::Long);
        bench.input(Input::Turn(-2));
        bench.press(Button::Yellow);
        assert_eq!((bench.alarm.wake_up_light(), bench.alarm.light()), (WakeUpLight::default(), Level::OFF));
        assert_eq!(bench.chosen_row(), "Wake-up light");
    }

    #[test]
    fn leaving_the_app_while_setting_the_brightness_puts_the_light_out() {
        let mut bench = Bench::new();
        bench.press(Button::Long);
        bench.input(Input::Turn(4));
        bench.press(Button::Long);
        bench.press(Button::Long);
        assert_eq!(bench.alarm.light(), Level::percent(100));
        Screen::left(&mut bench.screen);
        assert_eq!(bench.alarm.light(), Level::OFF);
    }

    #[test]
    fn a_ringtone_is_named_without_its_extension() {
        assert_eq!(ringtone_name(&lost_ark(), Language::English), "Lost Ark");
        assert_eq!(ringtone_name(&Ringtone::Chime, Language::English), "Chime");
    }

    #[test]
    fn ringing_the_long_button_snoozes_and_holding_both_stops() {
        let mut bench = Bench::new();
        bench.alarm.set_time_on(Weekday::Saturday, TimeOfDay::new(7, 1));
        bench.alarm.switch_on();
        bench.at(UtcTime::from_unix_seconds(saturday_at_seven().unix_seconds() + 60));
        assert_eq!(bench.alarm.state(), AlarmState::Ringing);
        bench.press(Button::Yellow);
        bench.input(Input::Turn(3));
        assert_eq!(bench.alarm.state(), AlarmState::Ringing, "the yellow button and the wheel do nothing");
        assert!(bench.alarm.schedule().enabled);
        bench.press(Button::Long);
        assert!(matches!(bench.alarm.state(), AlarmState::Snoozed { .. }));
        bench.press(Button::Long);
        bench.press(Button::Yellow);
        assert!(matches!(bench.alarm.state(), AlarmState::Snoozed { .. }), "snoozing, only holding both stops");
        bench.input(Input::HoldYellowAndLong);
        assert!(matches!(bench.alarm.state(), AlarmState::Waiting { .. }));
        assert!(bench.shows_clock());
    }

    #[test]
    fn the_screen_changes_with_the_minute_and_the_schedule() {
        let bench = Bench::new();
        let version = || Screen::version(&bench.screen);
        let before = version();
        bench.at(UtcTime::from_unix_seconds(saturday_at_seven().unix_seconds() + 30));
        assert_eq!(version(), before);
        bench.at(UtcTime::from_unix_seconds(saturday_at_seven().unix_seconds() + 60));
        let a_minute_later = version();
        assert_ne!(a_minute_later, before);
        bench.alarm.switch_on();
        assert_ne!(version(), a_minute_later);
    }

    #[test]
    fn the_weather_shows_once_forecast_and_the_screen_changes_with_it() {
        let bench = Bench::new();
        let (version, before) = (Screen::version(&bench.screen), bench.clock_page());
        assert_eq!((before.today, before.hours.len()), (None, 0));
        bench.weather.refresh_if_due(std::time::Instant::now());
        assert_ne!(Screen::version(&bench.screen), version);
        let after = bench.clock_page();
        assert_eq!(after.today.map(|today| today.high), Some(Degrees(14)));
        assert_eq!(after.hours.len(), day_weather::HOURS_SHOWN);
    }

    #[test]
    fn the_wheel_moves_through_the_hours_and_stops_at_either_end() {
        let mut bench = Bench::new();
        bench.input(Input::Turn(3));
        bench.weather.refresh_if_due(std::time::Instant::now());
        assert_eq!(bench.first_hour_shown(), Some(7), "no forecast, nothing to move through");
        bench.input(Input::Turn(3));
        assert_eq!(bench.first_hour_shown(), Some(10));
        bench.input(Input::Turn(-10));
        assert_eq!(bench.first_hour_shown(), Some(7));
        bench.input(Input::Turn(100));
        assert_eq!(bench.first_hour_shown(), Some(23), "the last hours still fill the column");
        assert_eq!(bench.clock_page().hours.len(), day_weather::HOURS_SHOWN);
        Screen::entered(&mut bench.screen);
        assert_eq!(bench.first_hour_shown(), Some(7), "back to the hour under way");
    }

    #[test]
    fn the_next_alarm_is_named_by_its_day() {
        let bench = Bench::new();
        bench.alarm.set_time_on(Weekday::Sunday, TimeOfDay::new(8, 30));
        assert_eq!(bench.clock_page().alarm, "Alarm off");
        bench.alarm.switch_on();
        assert_eq!(bench.clock_page().alarm, "Alarm tomorrow at 08:30");
        bench.alarm.set_time_on(Weekday::Sunday, None);
        bench.alarm.set_time_on(Weekday::Tuesday, TimeOfDay::new(6, 5));
        assert_eq!(bench.clock_page().alarm, "Alarm Tuesday at 06:05");
    }

    #[test]
    fn the_part_of_a_value_being_set_is_in_brackets() {
        let mut bench = Bench::new();
        bench.alarm.set_time_on(Weekday::Saturday, TimeOfDay::new(6, 30));
        bench.press(Button::Long);
        assert_eq!(bench.value_of("Saturday"), "06:30");
        bench.press(Button::Long);
        assert_eq!(bench.value_of("Saturday"), "[06]:30");
        bench.press(Button::Long);
        assert_eq!(bench.value_of("Saturday"), "06:[30]");
        bench.press(Button::Long);
        bench.input(Input::Turn(1));
        bench.press(Button::Long);
        bench.input(Input::Turn(-8));
        assert_eq!(bench.value_of("Sunday"), "[off]");
        bench.press(Button::Long);
        assert_eq!(bench.value_of("Sunday"), "off");
        bench.input(Input::Turn(1));
        bench.press(Button::Long);
        assert_eq!(bench.value_of("Ringtone"), "[Chime]");
        assert_eq!(bench.settings_page().title, "Alarm settings (alarm off)");
    }

    #[test]
    fn ringing_the_hint_says_how_to_snooze_and_stop() {
        let bench = Bench::new();
        assert_eq!(bench.clock_page().hint, "yellow: alarm on/off   long: settings   wheel: hours");
        bench.alarm.set_time_on(Weekday::Saturday, TimeOfDay::new(7, 1));
        bench.alarm.switch_on();
        bench.at(UtcTime::from_unix_seconds(saturday_at_seven().unix_seconds() + 60));
        assert_eq!(bench.clock_page().hint, format!("long: snooze {} min   hold yellow and long: stop", SNOOZE.as_secs() / 60));
        assert_eq!(bench.clock_page().alarm, "Good morning!");
    }

    /// Its sound plays until it is silenced.
    #[derive(Clone, Default)]
    struct FakeSpeech(Arc<AtomicBool>);

    impl UpdatePlayer for FakeSpeech {
        fn play(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }

        fn preview(&mut self) {
            self.play();
        }

        fn turn_to(&mut self, _: Volume) {}

        fn silence(&mut self) {
            self.0.store(false, Ordering::Relaxed);
        }

        fn is_playing(&self) -> bool {
            self.0.load(Ordering::Relaxed)
        }
    }

    struct DummyUpdateSource;

    impl UpdateSource for DummyUpdateSource {
        fn report(&mut self, _next_alarm: Option<LocalTime>) -> Result<(), Unavailable> {
            Ok(())
        }

        fn fetch(&mut self, _alarm: LocalTime) -> Result<(), Unavailable> {
            Ok(())
        }
    }

    #[test]
    fn while_the_morning_update_plays_yellow_and_long_only_stop_it() {
        for button in [Button::Yellow, Button::Long] {
            let mut bench = Bench::new();
            let mut speech = FakeSpeech::default();
            bench.set_up_morning_update(&speech);
            speech.play();
            assert_eq!(bench.clock_page().hint, "yellow or long: stop the morning update");
            bench.press(button);
            assert!(!speech.is_playing());
            assert!(bench.shows_clock(), "the settings stay closed");
            assert_eq!(bench.clock_page().alarm, "Alarm off", "and the alarm is not switched on");
            assert_eq!(bench.clock_page().hint, "yellow: alarm on/off   long: settings   wheel: hours");
        }
    }

    fn dutch(bench: &Bench) -> Vec<String> {
        bench.screen.ui_state(Language::Dutch).describe().text()
    }

    fn assert_says(shown: &[String], lines: &[&str]) {
        for line in lines {
            assert!(shown.iter().any(|shown| shown == line), "no {line:?} in {shown:?}");
        }
    }

    #[test]
    fn in_dutch_the_clock_the_alarm_and_the_settings_are_in_dutch() {
        let mut bench = Bench::new();
        assert_says(&dutch(&bench), &["date Zaterdag 26 september", "alarm Wekker uit"]);
        bench.press(Button::Yellow);
        assert_says(&dutch(&bench), &["alarm Geen wektijd ingesteld"]);
        bench.alarm.set_time_on(Weekday::Tuesday, TimeOfDay::new(7, 30));
        bench.at(saturday_at_seven());
        assert_says(&dutch(&bench), &["alarm Wekker dinsdag om 07:30"]);
        let AlarmUiState::Clock(page) = bench.screen.ui_state(Language::Dutch) else { panic!("the settings are shown") };
        assert_eq!(page.short_alarm.as_deref(), Some("07:30 DINSDAG"));
        bench.press(Button::Long);
        assert_says(&dutch(&bench), &["title Wekkerinstellingen (wekker aan)", "row Zaterdag uit *", "row Dinsdag 07:30", "row Wekkergeluid Bel", "row Wekkerlicht 30 min, 100%"]);
    }

    #[test]
    fn every_hint_and_setting_name_fits_in_each_language() {
        let mut bench = Bench::new();
        bench.set_up_morning_update(&FakeSpeech::default());
        bench.press(Button::Long);
        let day = Weekday::Monday;
        let light = bench.alarm.wake_up_light();
        let steps = [
            SettingsStep::Choosing { row: Row::Ringtone },
            SettingsStep::Hour { day, time_to_put_back: None },
            SettingsStep::Minute { day, time_to_put_back: None },
            SettingsStep::Ringtone { to_put_back: Ringtone::Chime },
            SettingsStep::AlarmVolume { to_put_back: Volume::percent(1) },
            SettingsStep::LightMinutes { to_put_back: light },
            SettingsStep::LightBrightness { to_put_back: light },
        ];
        let across = ui::text::chars_across(382, &ui::text::HINT);
        for language in Language::ALL {
            for step in &steps {
                let page = bench.screen.settings_page(step, language);
                assert!(page.hint.chars().count() <= across, "{}", page.hint);
                assert!(page.rows().all(|row| row.name.chars().count() < 14), "{page:?}");
            }
        }
    }
}
