mod description;
mod drawing;
mod minimal_drawing;
mod ui_state;

use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Duration;

use domain::language::Language;
use ui::controls::{Button, Input};
use ui::mark::Mark;
use ui::Screen;

pub use ui_state::{Count, ModeTab, TimerPage};

use crate::domain::timer::{Mode, Stretch, Timer, TimerState, ROUNDS, SHORT_BREAK};

pub struct TimerScreen {
    timer: Timer,
}

impl TimerScreen {
    pub fn new(timer: Timer) -> Self {
        Self { timer }
    }

    fn page(&self, language: Language) -> TimerPage {
        let settings = self.timer.settings();
        let modes = Mode::ALL.map(|mode| ModeTab { name: mode_name(mode, language), mark: if mode == settings.mode { Mark::Chosen } else { Mark::Plain } });
        let (count, status, hint) = match self.timer.state() {
            TimerState::Set => (
                Count::Minutes(settings.length_of(settings.mode).as_minutes()),
                ready(settings.mode, language),
                language.pick("wheel: minutes   yellow: start   long: mode", "wiel: minuten   geel: start   lang: soort"),
            ),
            TimerState::Counting { stretch: Stretch::Nap, left } => (count_of(left), counting(Stretch::Nap, language), language.pick("yellow: stop", "geel: stop")),
            TimerState::Counting { stretch, left } => (count_of(left), counting(stretch, language), language.pick("yellow: pause   long: stop", "geel: pauze   lang: stop")),
            TimerState::Paused { stretch, left } => (count_of(left), format!("{}: {}", language.pick("Paused", "Gepauzeerd"), counting(stretch, language)), language.pick("yellow: go on   long: stop", "geel: verder   lang: stop")),
            TimerState::Ringing { after: Stretch::Nap } => (Count::Seconds(0), language.pick("Time to wake up", "Tijd om wakker te worden").into(), language.pick("yellow: stop", "geel: stop")),
            TimerState::Ringing { .. } => (Count::Seconds(0), language.pick("Time is up", "De tijd is om").into(), language.pick("yellow: stop", "geel: stop")),
        };
        let short_status = match self.timer.state() {
            TimerState::Set => None,
            TimerState::Paused { .. } => Some(language.pick("Paused", "Gepauzeerd").into()),
            TimerState::Counting { .. } | TimerState::Ringing { .. } => Some(status.clone()),
        };
        TimerPage { modes, count, status, short_status, hint }
    }

    /// During a nap, only yellow does anything, so that a person who is half awake cannot
    /// change a setting by mistake.
    fn on_timer_input(&self, input: Input) {
        match (self.timer.state(), input) {
            (TimerState::Set, Input::Turn(detents)) => self.timer.turn_length(detents),
            (TimerState::Set, Input::Press(Button::Yellow)) => self.timer.start(),
            (TimerState::Set, Input::Press(Button::Long)) => self.timer.choose_next_mode(),
            (TimerState::Counting { stretch: Stretch::Nap, .. } | TimerState::Ringing { .. }, Input::Press(Button::Yellow)) => self.timer.stop(),
            (TimerState::Counting { stretch: Stretch::Nap, .. }, _) => {}
            (TimerState::Ringing { .. }, Input::Press(Button::Long)) => self.timer.stop(),
            (TimerState::Counting { .. } | TimerState::Paused { .. }, Input::Press(Button::Yellow)) => self.timer.pause_or_go_on(),
            (TimerState::Counting { .. } | TimerState::Paused { .. }, Input::Press(Button::Long)) => self.timer.stop(),
            (_, Input::Turn(_) | Input::HoldYellowAndLong) => {}
        }
    }
}

impl Screen for TimerScreen {
    type UiState = TimerPage;

    fn ui_state(&self, language: Language) -> TimerPage {
        self.page(language)
    }

    fn version(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        (self.timer.revision(), self.page(Language::English).count).hash(&mut hasher);
        hasher.finish()
    }

    fn on_input(&mut self, input: Input) {
        self.on_timer_input(input);
    }
}

fn mode_name(mode: Mode, language: Language) -> &'static str {
    match mode {
        Mode::Countdown => "Timer",
        Mode::Pomodoro => "Pomodoro",
        Mode::Nap => language.pick("Nap", "Dutje"),
    }
}

fn ready(mode: Mode, language: Language) -> String {
    match mode {
        Mode::Countdown => language.pick("Rings once it is over", "Gaat af als de tijd om is").into(),
        Mode::Pomodoro => match language {
            Language::English => format!("Work, then {} min of rest; {ROUNDS} rounds", SHORT_BREAK.as_minutes()),
            Language::Dutch => format!("Werk, dan {} min rust; {ROUNDS} rondes", SHORT_BREAK.as_minutes()),
        },
        Mode::Nap => language.pick("Lights out, then the light rises", "Licht uit, daarna gaat het aan").into(),
    }
}

fn counting(stretch: Stretch, language: Language) -> String {
    match stretch {
        Stretch::Countdown => language.pick("Counting down", "Telt af").into(),
        Stretch::Work { round } => format!("{}, {}", language.pick("Work", "Werk"), round_of(round, language)),
        Stretch::Break { round } => format!("{}, {}", language.pick("Break", "Pauze"), round_of(round, language)),
        Stretch::LongBreak => language.pick("Long break", "Lange pauze").into(),
        Stretch::Nap => language.pick("Napping", "Dutje bezig").into(),
    }
}

fn round_of(round: u8, language: Language) -> String {
    match language {
        Language::English => format!("round {round} of {ROUNDS}"),
        Language::Dutch => format!("ronde {round} van {ROUNDS}"),
    }
}

/// A minute or a second that has started counts as a whole one.
fn count_of(left: Duration) -> Count {
    let seconds = left.as_secs() + u64::from(left.subsec_nanos() > 0);
    match seconds.div_ceil(60) {
        0 | 1 => Count::Seconds(u8::try_from(seconds).unwrap_or(60)),
        minutes => Count::Minutes(u16::try_from(minutes).unwrap_or(u16::MAX)),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    use domain::apps::Foreground;

    use super::*;
    use crate::domain::timer::{Ringer, TimerSettings, TimerSettingsStore, Volume};

    struct StubTimerSettingsStore;
    impl TimerSettingsStore for StubTimerSettingsStore {
        fn load(&mut self) -> Option<TimerSettings> {
            None
        }
        fn save(&mut self, _: &TimerSettings) {}
    }

    #[derive(Clone, Default)]
    struct StubRinger(Arc<Mutex<bool>>);
    impl Ringer for StubRinger {
        fn ring(&mut self, _: Volume) {
            *self.0.lock().unwrap() = true;
        }
        fn chime(&mut self, _: Volume) {}
        fn silence(&mut self) {
            *self.0.lock().unwrap() = false;
        }
    }

    struct Bench {
        screen: TimerScreen,
        timer: Timer,
        ringer: StubRinger,
        start: Instant,
    }

    impl Bench {
        fn new() -> Self {
            let ringer = StubRinger::default();
            let timer = Timer::new(Box::new(StubTimerSettingsStore), Box::new(ringer.clone()), Foreground::new(crate::ID));
            let bench = Self { screen: TimerScreen::new(timer.clone()), timer, ringer, start: Instant::now() };
            bench.after(Duration::ZERO);
            bench
        }

        fn after(&self, elapsed: Duration) {
            self.timer.tick(self.start + elapsed);
        }

        fn input(&mut self, input: Input) {
            Screen::on_input(&mut self.screen, input);
        }

        fn press(&mut self, button: Button) {
            self.input(Input::Press(button));
        }

        fn chosen_mode(&self) -> &'static str {
            let page = self.screen.ui_state(Language::English);
            let chosen: Vec<&'static str> = page.modes.iter().filter(|tab| tab.mark == Mark::Chosen).map(|tab| tab.name).collect();
            let [mode] = chosen[..] else { panic!("modes chosen: {chosen:?}") };
            mode
        }
    }

    #[test]
    fn set_the_wheel_turns_the_minutes_and_the_long_button_the_mode() {
        let mut bench = Bench::new();
        assert_eq!((bench.chosen_mode(), bench.screen.ui_state(Language::English).count), ("Timer", Count::Minutes(10)));
        bench.input(Input::Turn(-2));
        assert_eq!(bench.screen.ui_state(Language::English).count, Count::Minutes(8));
        bench.press(Button::Long);
        assert_eq!((bench.chosen_mode(), bench.screen.ui_state(Language::English).count), ("Pomodoro", Count::Minutes(25)));
        assert_eq!(bench.screen.ui_state(Language::English).status, "Work, then 5 min of rest; 4 rounds");
        assert_eq!(bench.screen.ui_state(Language::English).short_status, None);
        bench.press(Button::Long);
        bench.press(Button::Long);
        assert_eq!((bench.chosen_mode(), bench.screen.ui_state(Language::English).count), ("Timer", Count::Minutes(8)));
    }

    #[test]
    fn yellow_starts_pauses_and_goes_on_and_long_stops() {
        let mut bench = Bench::new();
        bench.press(Button::Yellow);
        assert_eq!(bench.screen.ui_state(Language::English).hint, "yellow: pause   long: stop");
        bench.input(Input::Turn(5));
        bench.press(Button::Yellow);
        assert_eq!(bench.screen.ui_state(Language::English).status, "Paused: Counting down");
        assert_eq!(bench.screen.ui_state(Language::English).short_status.as_deref(), Some("Paused"));
        assert_eq!(bench.screen.ui_state(Language::English).hint, "yellow: go on   long: stop");
        bench.press(Button::Yellow);
        assert_eq!(bench.screen.ui_state(Language::English).count, Count::Minutes(10), "the wheel changed nothing");
        bench.press(Button::Long);
        assert_eq!(bench.timer.state(), TimerState::Set);
    }

    #[test]
    fn the_count_goes_by_the_minute_then_by_the_second_over_the_last() {
        let mut bench = Bench::new();
        bench.press(Button::Yellow);
        let version = Screen::version(&bench.screen);
        bench.after(Duration::from_secs(30));
        assert_eq!(Screen::version(&bench.screen), version);
        assert_eq!(bench.screen.ui_state(Language::English).count, Count::Minutes(10));
        bench.after(Duration::from_secs(61));
        assert_ne!(Screen::version(&bench.screen), version);
        assert_eq!(bench.screen.ui_state(Language::English).count, Count::Minutes(9));
        bench.after(Duration::from_secs(540));
        assert_eq!(bench.screen.ui_state(Language::English).count, Count::Seconds(60));
        bench.after(Duration::from_millis(581_500));
        assert_eq!(bench.screen.ui_state(Language::English).count, Count::Seconds(19));
    }

    #[test]
    fn ringing_either_button_stops_it() {
        for button in [Button::Yellow, Button::Long] {
            let mut bench = Bench::new();
            bench.press(Button::Yellow);
            bench.after(Duration::from_secs(600));
            assert_eq!(bench.screen.ui_state(Language::English).status, "Time is up");
            assert!(*bench.ringer.0.lock().unwrap());
            bench.press(button);
            assert_eq!(bench.timer.state(), TimerState::Set);
            assert!(!*bench.ringer.0.lock().unwrap());
        }
    }

    #[test]
    fn napping_only_yellow_does_anything_and_it_stops() {
        let mut bench = Bench::new();
        bench.press(Button::Long);
        bench.press(Button::Long);
        bench.press(Button::Yellow);
        assert_eq!((bench.screen.ui_state(Language::English).status.as_str(), bench.screen.ui_state(Language::English).hint), ("Napping", "yellow: stop"));
        bench.press(Button::Long);
        bench.input(Input::HoldYellowAndLong);
        assert!(matches!(bench.timer.state(), TimerState::Counting { stretch: Stretch::Nap, .. }));
        bench.press(Button::Yellow);
        assert_eq!(bench.timer.state(), TimerState::Set);
    }

    #[test]
    fn a_nap_over_says_to_wake_up() {
        let mut bench = Bench::new();
        bench.press(Button::Long);
        bench.press(Button::Long);
        bench.press(Button::Yellow);
        bench.after(Duration::from_secs(20 * 60));
        assert_eq!((bench.screen.ui_state(Language::English).count, bench.screen.ui_state(Language::English).status.as_str()), (Count::Seconds(0), "Time to wake up"));
    }

    #[test]
    fn a_pomodoro_says_its_round() {
        let mut bench = Bench::new();
        bench.press(Button::Long);
        bench.press(Button::Yellow);
        assert_eq!(bench.screen.ui_state(Language::English).status, "Work, round 1 of 4");
        assert_eq!(bench.screen.ui_state(Language::English).short_status.as_deref(), Some("Work, round 1 of 4"));
        bench.after(Duration::from_secs(25 * 60));
        assert_eq!((bench.screen.ui_state(Language::English).status.as_str(), bench.screen.ui_state(Language::English).count), ("Break, round 1 of 4", Count::Minutes(5)));
    }

    #[test]
    fn in_dutch_the_modes_and_the_rounds_are_in_dutch() {
        let mut bench = Bench::new();
        assert_eq!(bench.screen.ui_state(Language::Dutch).modes.map(|tab| tab.name), ["Timer", "Pomodoro", "Dutje"]);
        bench.press(Button::Long);
        bench.press(Button::Yellow);
        bench.after(Duration::from_secs(1));
        assert_eq!(bench.screen.ui_state(Language::Dutch).status, "Werk, ronde 1 van 4");
    }
}
