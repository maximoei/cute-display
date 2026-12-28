//! An alarm rings when the clock passes its time between two readings. If the clock is set
//! forward past the alarm time by less than [`RING_FOR`], the alarm still rings. If the
//! time is set, or the alarm is switched on, after the alarm time has passed, it does not
//! ring. At start, an alarm missed while the device was off does not ring. If the clock is
//! set back past an alarm that rang, the alarm rings again.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use domain::apps::Foreground;
use domain::calendar::Weekday;
use domain::lighting::Level;
use domain::time::{LocalTime, TimeOfDay};
pub use domain::sound::Volume;

use crate::domain::home_link::AlarmChange;
use crate::domain::wake_up_light::WakeUpLight;
use crate::ID;

pub const SNOOZE: Duration = Duration::from_secs(9 * 60);
/// Also the longest time by which the clock can jump past an alarm, and the alarm still
/// rings.
pub const RING_FOR: Duration = Duration::from_secs(15 * 60);
/// An alarm this close must not be missed because the clock restarts.
const SOON: Duration = Duration::from_secs(15 * 60);
pub const VOLUME_RISES_OVER: Duration = Duration::from_secs(60);
/// Of the alarm's volume.
const FIRST_PERCENT: u8 = 10;
const PREVIEW_VOLUME: Volume = Volume::percent(30);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AlarmSchedule {
    pub enabled: bool,
    /// Monday first; `None` means no alarm that day.
    times: [Option<TimeOfDay>; 7],
}

impl AlarmSchedule {
    pub fn time_on(&self, day: Weekday) -> Option<TimeOfDay> {
        self.times.get(day.days_since_monday()).copied().flatten()
    }

    pub fn set_time_on(&mut self, day: Weekday, time: Option<TimeOfDay>) {
        if let Some(slot) = self.times.get_mut(day.days_since_monday()) {
            *slot = time;
        }
    }

    /// Ignores whether the alarm is enabled.
    pub fn next_from(&self, from: LocalTime) -> Option<LocalTime> {
        let from_seconds = from.seconds_since_epoch();
        (0..=7).find_map(|days| {
            let date = from.date.plus_days(days);
            let time_of_day = self.time_on(date.weekday())?;
            let at = LocalTime { date, time_of_day, second: 0 };
            (at.seconds_since_epoch() >= from_seconds).then_some(at)
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Ringtone {
    /// Played without a file, so there is always a ringtone.
    #[default]
    Chime,
    /// One of the alarm's files, by its name.
    Recorded(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlarmSettings {
    pub schedule: AlarmSchedule,
    pub ringtone: Ringtone,
    /// What the alarm rises to.
    pub volume: Volume,
    /// `None` until a person sets it here: then its own conf file says it.
    pub update_volume: Option<Volume>,
    pub wake_up_light: WakeUpLight,
}

impl Default for AlarmSettings {
    fn default() -> Self {
        Self {
            schedule: AlarmSchedule::default(),
            ringtone: Ringtone::default(),
            volume: Volume::percent(100),
            update_volume: None,
            wake_up_light: WakeUpLight::default(),
        }
    }
}

pub trait AlarmSettingsStore: Send {
    fn load(&mut self) -> Option<AlarmSettings>;
    fn save(&mut self, settings: &AlarmSettings);
}

pub trait Ringer: Send {
    /// The names of the files it can play as a ringtone.
    fn recordings(&self) -> Vec<String>;
    /// Starts `ringtone`, or continues it at `volume` if it is the one ringing.
    fn ring(&mut self, ringtone: &Ringtone, volume: Volume);
    fn silence(&mut self);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlarmState {
    Waiting { next: Option<LocalTime> },
    Ringing,
    Snoozed { until: LocalTime },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Preview {
    Softly,
    AtTheAlarmsVolume,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Waiting,
    /// Waiting, while the ringtone plays.
    Previewing(Preview),
    Ringing { since: LocalTime },
    Snoozed { until: LocalTime },
}

struct Inner {
    settings: AlarmSettings,
    phase: Phase,
    last_reading: Option<LocalTime>,
    sounding: bool,
    stopped_by_hand: bool,
    woken: bool,
    /// The light shines at its full brightness, for a person who is setting it.
    showing_light: bool,
    revision: u64,
    store: Box<dyn AlarmSettingsStore>,
    ringer: Box<dyn Ringer>,
    foreground: Foreground,
}

#[derive(Clone)]
pub struct AlarmClock(Arc<Mutex<Inner>>);

impl AlarmClock {
    pub fn new(mut store: Box<dyn AlarmSettingsStore>, ringer: Box<dyn Ringer>, foreground: Foreground) -> Self {
        let settings = store.load().unwrap_or_default();
        let (phase, last_reading) = (Phase::Waiting, None);
        let inner = Inner { settings, phase, last_reading, sounding: false, stopped_by_hand: false, woken: false, showing_light: false, revision: 0, store, ringer, foreground };
        Self(Arc::new(Mutex::new(inner)))
    }

    pub fn schedule(&self) -> AlarmSchedule {
        self.lock().settings.schedule
    }

    pub fn ringtone(&self) -> Ringtone {
        self.lock().settings.ringtone.clone()
    }

    /// The chime first, because it is always there.
    pub fn ringtones(&self) -> Vec<Ringtone> {
        let recordings = self.lock().ringer.recordings();
        std::iter::once(Ringtone::Chime).chain(recordings.into_iter().map(Ringtone::Recorded)).collect()
    }

    /// During a preview, the new ringtone plays at once.
    pub fn set_ringtone(&self, ringtone: Ringtone) {
        self.change_settings(|settings| settings.ringtone = ringtone);
        self.lock().sound();
    }

    /// Plays the ringtone softly until the preview ends, or the alarm rings.
    pub fn preview(&self) {
        self.start(Preview::Softly);
    }

    /// Plays the ringtone as loud as the alarm gets, until the preview ends, or the alarm
    /// rings.
    pub fn preview_volume(&self) {
        self.start(Preview::AtTheAlarmsVolume);
    }

    fn start(&self, preview: Preview) {
        let mut inner = self.lock();
        if inner.phase == Phase::Waiting {
            inner.phase = Phase::Previewing(preview);
            inner.sound();
        }
    }

    pub fn end_preview(&self) {
        let mut inner = self.lock();
        if let Phase::Previewing(_) = inner.phase {
            inner.phase = Phase::Waiting;
            inner.sound();
        }
    }

    pub fn volume(&self) -> Volume {
        self.lock().settings.volume
    }

    /// Heard at once if the ringtone plays.
    pub fn set_volume(&self, volume: Volume) {
        self.change_settings(|settings| settings.volume = volume);
        self.lock().sound();
    }

    pub fn update_volume(&self) -> Option<Volume> {
        self.lock().settings.update_volume
    }

    pub fn set_update_volume(&self, volume: Volume) {
        self.change_settings(|settings| settings.update_volume = Some(volume));
    }

    pub fn wake_up_light(&self) -> WakeUpLight {
        self.lock().settings.wake_up_light
    }

    pub fn set_wake_up_light(&self, light: WakeUpLight) {
        self.change_settings(|settings| settings.wake_up_light = light);
    }

    /// Until [`Self::stop_showing_light`], or until the alarm rings.
    pub fn show_light(&self) {
        self.lock().showing_light = true;
    }

    pub fn stop_showing_light(&self) {
        self.lock().showing_light = false;
    }

    pub fn state(&self) -> AlarmState {
        let inner = self.lock();
        match inner.phase {
            Phase::Waiting | Phase::Previewing(_) => AlarmState::Waiting { next: inner.next_alarm() },
            Phase::Ringing { .. } => AlarmState::Ringing,
            Phase::Snoozed { until } => AlarmState::Snoozed { until },
        }
    }

    pub fn revision(&self) -> u64 {
        self.lock().revision
    }

    pub fn switch_on(&self) {
        self.change_settings(|settings| settings.schedule.enabled = true);
    }

    pub fn switch_off(&self) {
        self.change_settings(|settings| settings.schedule.enabled = false);
        self.stop();
    }

    pub fn switch_on_or_off(&self) {
        if self.schedule().enabled { self.switch_off() } else { self.switch_on() }
    }

    pub fn set_time_on(&self, day: Weekday, time: Option<TimeOfDay>) {
        self.change_settings(|settings| settings.schedule.set_time_on(day, time));
    }

    /// Saved at once, and once.
    pub fn take_over(&self, change: &AlarmChange) {
        self.change_settings(|settings| {
            for (day, time) in &change.times {
                settings.schedule.set_time_on(*day, *time);
            }
            settings.schedule.enabled = change.enabled.unwrap_or(settings.schedule.enabled);
        });
        if change.enabled == Some(false) {
            self.stop();
        }
    }

    pub fn stop(&self) {
        let mut inner = self.lock();
        if let Phase::Ringing { .. } | Phase::Snoozed { .. } = inner.phase {
            inner.enter(Phase::Waiting);
            inner.stopped_by_hand = true;
        }
    }

    /// True once after a person stopped the alarm, when the ringtone is silent.
    pub fn take_woken(&self) -> bool {
        std::mem::take(&mut self.lock().woken)
    }

    /// The next one of the schedule, whatever rings or snoozes now.
    pub fn next_alarm(&self) -> Option<LocalTime> {
        self.lock().next_alarm()
    }

    pub fn snooze(&self) {
        let mut inner = self.lock();
        if let (Phase::Ringing { .. }, Some(now)) = (inner.phase, inner.last_reading) {
            let until = LocalTime::from_seconds_since_epoch(now.seconds_since_epoch() + seconds(SNOOZE));
            inner.enter(Phase::Snoozed { until });
        }
    }

    /// Also true while it rings or is snoozed.
    pub fn rings_soon(&self) -> bool {
        let inner = self.lock();
        match (inner.phase, inner.last_reading, inner.next_alarm()) {
            (Phase::Ringing { .. } | Phase::Snoozed { .. }, _, _) => true,
            (_, Some(now), Some(next)) => next.seconds_since_epoch() - now.seconds_since_epoch() <= seconds(SOON),
            _ => false,
        }
    }

    pub fn light(&self) -> Level {
        let inner = self.lock();
        let light = inner.settings.wake_up_light;
        if inner.showing_light {
            return light.full();
        }
        match (inner.phase, inner.last_reading) {
            (Phase::Ringing { .. } | Phase::Snoozed { .. }, _) => light.full(),
            (Phase::Waiting | Phase::Previewing(_), Some(now)) => inner.next_alarm().map_or(Level::OFF, |alarm| {
                let ahead = alarm.seconds_since_epoch() - now.seconds_since_epoch();
                light.level(Duration::from_secs(u64::try_from(ahead).unwrap_or(0)))
            }),
            (Phase::Waiting | Phase::Previewing(_), None) => Level::OFF,
        }
    }

    pub fn tick(&self, now: LocalTime) {
        let mut inner = self.lock();
        let previous = inner.last_reading.replace(now);
        let now_seconds = now.seconds_since_epoch();
        match inner.phase {
            Phase::Waiting | Phase::Previewing(_) => {
                let enabled = inner.settings.schedule.enabled;
                let passed = previous
                    .and_then(|previous| inner.settings.schedule.next_from(one_second_after(previous)))
                    .is_some_and(|alarm| (0..seconds(RING_FOR)).contains(&(now_seconds - alarm.seconds_since_epoch())));
                if enabled && passed {
                    inner.enter(Phase::Ringing { since: now });
                    inner.foreground.bring_to_front(ID);
                }
            }
            Phase::Ringing { since } if now_seconds - since.seconds_since_epoch() >= seconds(RING_FOR) => {
                inner.enter(Phase::Waiting);
            }
            Phase::Ringing { .. } => {}
            Phase::Snoozed { until } if now_seconds >= until.seconds_since_epoch() => {
                inner.enter(Phase::Ringing { since: now });
                inner.foreground.bring_to_front(ID);
            }
            Phase::Snoozed { .. } => {}
        }
        inner.sound();
        inner.woken |= std::mem::take(&mut inner.stopped_by_hand);
    }

    fn change_settings(&self, change: impl FnOnce(&mut AlarmSettings)) {
        let mut inner = self.lock();
        change(&mut inner.settings);
        let Inner { store, settings, .. } = &mut *inner;
        store.save(settings);
        inner.revision = inner.revision.wrapping_add(1);
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Inner {
    fn next_alarm(&self) -> Option<LocalTime> {
        let now = self.last_reading?;
        if !self.settings.schedule.enabled {
            return None;
        }
        self.settings.schedule.next_from(one_second_after(now))
    }

    fn enter(&mut self, phase: Phase) {
        self.phase = phase;
        self.showing_light = false;
        self.revision = self.revision.wrapping_add(1);
    }

    fn sound(&mut self) {
        let volume = match (self.phase, self.last_reading) {
            (Phase::Ringing { since }, Some(now)) => {
                let rising = percent_of(now.seconds_since_epoch() - since.seconds_since_epoch(), seconds(VOLUME_RISES_OVER));
                Some(risen_to(self.settings.volume, rising))
            }
            (Phase::Previewing(Preview::Softly), _) => Some(PREVIEW_VOLUME.min(self.settings.volume)),
            (Phase::Previewing(Preview::AtTheAlarmsVolume), _) => Some(self.settings.volume),
            _ => None,
        };
        match volume {
            Some(volume) => {
                self.ringer.ring(&self.settings.ringtone, volume);
                self.sounding = true;
            }
            None if self.sounding => {
                self.ringer.silence();
                self.sounding = false;
            }
            None => {}
        }
    }
}

fn risen_to(volume: Volume, rising: Level) -> Volume {
    let share = u16::from(FIRST_PERCENT) + u16::from(100 - FIRST_PERCENT) * u16::from(rising.as_percent()) / 100;
    let percent = (u16::from(volume.as_percent()) * share).div_ceil(100);
    Volume::percent(u8::try_from(percent).unwrap_or(100))
}

fn one_second_after(time: LocalTime) -> LocalTime {
    LocalTime::from_seconds_since_epoch(time.seconds_since_epoch() + 1)
}

fn seconds(duration: Duration) -> i64 {
    i64::try_from(duration.as_secs()).unwrap_or(i64::MAX)
}

fn percent_of(part: i64, whole: i64) -> Level {
    let percent = part.clamp(0, whole).saturating_mul(100) / whole.max(1);
    Level::percent(u8::try_from(percent).unwrap_or(100))
}

#[cfg(test)]
mod tests {
    use domain::apps::AppId;
    use domain::calendar::Date;

    use super::*;

    const WEATHER: AppId = AppId::new("weather");
    const RADAR: AppId = AppId::new("radar");

    #[derive(Clone, Default)]
    struct FakeAlarmSettingsStore(Arc<Mutex<Option<AlarmSettings>>>);

    impl AlarmSettingsStore for FakeAlarmSettingsStore {
        fn load(&mut self) -> Option<AlarmSettings> {
            self.0.lock().unwrap().clone()
        }
        fn save(&mut self, settings: &AlarmSettings) {
            *self.0.lock().unwrap() = Some(settings.clone());
        }
    }

    #[derive(Clone, Default)]
    struct StubRinger(Arc<Mutex<Option<(Ringtone, u8)>>>);

    impl Ringer for StubRinger {
        fn recordings(&self) -> Vec<String> {
            vec!["Zen.mp3".into()]
        }
        fn ring(&mut self, ringtone: &Ringtone, volume: Volume) {
            *self.0.lock().unwrap() = Some((ringtone.clone(), volume.as_percent()));
        }
        fn silence(&mut self) {
            *self.0.lock().unwrap() = None;
        }
    }

    impl StubRinger {
        fn volume(&self) -> Option<u8> {
            self.0.lock().unwrap().as_ref().map(|(_, volume)| *volume)
        }

        fn ringtone(&self) -> Option<Ringtone> {
            self.0.lock().unwrap().as_ref().map(|(ringtone, _)| ringtone.clone())
        }
    }

    fn zen() -> Ringtone {
        Ringtone::Recorded("Zen.mp3".into())
    }

    /// Saturday 26 September 2026 at `hour:minute:second`, and `days` later.
    fn at(days: i64, hour: u8, minute: u8, second: u8) -> LocalTime {
        let date = Date::new(2026, 9, 26).unwrap().plus_days(days);
        LocalTime { date, time_of_day: TimeOfDay::new(hour, minute).unwrap(), second }
    }

    fn seven_thirty() -> Option<TimeOfDay> {
        TimeOfDay::new(7, 30)
    }

    fn alarm_clock() -> (AlarmClock, StubRinger, Foreground) {
        let (ringer, foreground) = (StubRinger::default(), Foreground::new(WEATHER));
        let alarm = AlarmClock::new(Box::new(FakeAlarmSettingsStore::default()), Box::new(ringer.clone()), foreground.clone());
        alarm.set_time_on(Weekday::Saturday, seven_thirty());
        alarm.set_time_on(Weekday::Sunday, seven_thirty());
        alarm.switch_on();
        alarm.tick(at(0, 6, 0, 0));
        (alarm, ringer, foreground)
    }

    #[test]
    fn it_rings_soon_from_a_quarter_of_an_hour_before_until_it_is_stopped() {
        let (alarm, _, _) = alarm_clock();
        alarm.tick(at(0, 7, 14, 59));
        assert!(!alarm.rings_soon());
        alarm.tick(at(0, 7, 15, 0));
        assert!(alarm.rings_soon());
        alarm.tick(at(0, 7, 30, 0));
        assert!(alarm.rings_soon(), "ringing");
        alarm.snooze();
        assert!(alarm.rings_soon(), "snoozed");
        alarm.stop();
        assert!(!alarm.rings_soon());
        alarm.switch_off();
        alarm.tick(at(1, 7, 29, 0));
        assert!(!alarm.rings_soon(), "off");
    }

    #[test]
    fn each_day_has_its_own_time_or_none() {
        let mut schedule = AlarmSchedule::default();
        schedule.set_time_on(Weekday::Monday, TimeOfDay::new(6, 45));
        schedule.set_time_on(Weekday::Wednesday, TimeOfDay::new(8, 0));
        let friday = at(-1, 9, 0, 0);
        let (monday, wednesday) = (2, 4);
        assert_eq!(schedule.next_from(friday), Some(at(monday, 6, 45, 0)));
        assert_eq!(schedule.next_from(at(monday, 6, 45, 0)), Some(at(monday, 6, 45, 0)));
        assert_eq!(schedule.next_from(at(monday, 6, 45, 1)), Some(at(wednesday, 8, 0, 0)));
        assert_eq!(AlarmSchedule::default().next_from(friday), None);
    }

    #[test]
    fn a_week_from_now_is_still_next() {
        let mut schedule = AlarmSchedule::default();
        schedule.set_time_on(Weekday::Saturday, seven_thirty());
        assert_eq!(schedule.next_from(at(0, 7, 30, 1)), Some(at(7, 7, 30, 0)));
    }

    #[test]
    fn it_rings_at_the_time_brings_itself_forward_and_louder_and_louder() {
        let (alarm, ringer, foreground) = alarm_clock();
        alarm.tick(at(0, 7, 29, 59));
        assert_eq!(alarm.state(), AlarmState::Waiting { next: Some(at(0, 7, 30, 0)) });
        assert_eq!(ringer.volume(), None);
        alarm.tick(at(0, 7, 30, 0));
        assert_eq!(alarm.state(), AlarmState::Ringing);
        assert_eq!(foreground.app(), ID);
        assert_eq!(ringer.volume(), Some(FIRST_PERCENT));
        alarm.tick(at(0, 7, 30, 30));
        assert_eq!(ringer.volume(), Some(55));
        alarm.tick(at(0, 7, 31, 10));
        assert_eq!(ringer.volume(), Some(100));
    }

    #[test]
    fn it_rises_to_the_volume_chosen_and_is_never_silent() {
        let (alarm, ringer, _) = alarm_clock();
        alarm.set_volume(Volume::percent(40));
        alarm.tick(at(0, 7, 30, 0));
        assert_eq!(ringer.volume(), Some(4));
        alarm.tick(at(0, 7, 30, 30));
        assert_eq!(ringer.volume(), Some(22));
        alarm.tick(at(0, 7, 31, 0));
        assert_eq!(ringer.volume(), Some(40));
        alarm.set_volume(Volume::percent(1));
        alarm.tick(at(0, 7, 31, 1));
        assert_eq!(ringer.volume(), Some(1));
        alarm.snooze();
        alarm.tick(at(0, 7, 40, 1));
        assert_eq!(ringer.volume(), Some(1));
    }

    #[test]
    fn a_preview_of_the_volume_follows_it_and_the_soft_one_is_never_louder_than_the_alarm() {
        let (alarm, ringer, _) = alarm_clock();
        alarm.preview_volume();
        assert_eq!(ringer.volume(), Some(100));
        alarm.set_volume(Volume::percent(20));
        assert_eq!(ringer.volume(), Some(20));
        alarm.end_preview();
        assert_eq!(ringer.volume(), None);
        alarm.preview();
        assert_eq!(ringer.volume(), Some(20));
    }

    #[test]
    fn stopped_it_waits_for_the_next_day() {
        let (alarm, ringer, _) = alarm_clock();
        alarm.tick(at(0, 7, 30, 0));
        alarm.stop();
        alarm.tick(at(0, 7, 30, 1));
        assert_eq!(ringer.volume(), None);
        assert_eq!(alarm.state(), AlarmState::Waiting { next: Some(at(1, 7, 30, 0)) });
    }

    #[test]
    fn snoozed_it_rings_again_nine_minutes_later_softly_again() {
        let (alarm, ringer, foreground) = alarm_clock();
        alarm.tick(at(0, 7, 30, 0));
        alarm.tick(at(0, 7, 32, 0));
        alarm.snooze();
        alarm.tick(at(0, 7, 32, 0));
        assert_eq!(alarm.state(), AlarmState::Snoozed { until: at(0, 7, 41, 0) });
        assert_eq!(ringer.volume(), None);
        foreground.bring_to_front(RADAR);
        alarm.tick(at(0, 7, 41, 0));
        assert_eq!(alarm.state(), AlarmState::Ringing);
        assert_eq!(ringer.volume(), Some(FIRST_PERCENT));
        assert_eq!(foreground.app(), ID);
    }

    #[test]
    fn unanswered_it_gives_up_after_a_quarter_of_an_hour() {
        let (alarm, ringer, _) = alarm_clock();
        alarm.tick(at(0, 7, 30, 0));
        alarm.tick(at(0, 7, 44, 59));
        assert_eq!(alarm.state(), AlarmState::Ringing);
        alarm.tick(at(0, 7, 45, 0));
        assert_eq!(alarm.state(), AlarmState::Waiting { next: Some(at(1, 7, 30, 0)) });
        assert_eq!(ringer.volume(), None);
    }

    #[test]
    fn a_clock_set_forward_over_an_alarm_rings_it() {
        let (alarm, _, _) = alarm_clock();
        alarm.tick(at(0, 7, 29, 59));
        alarm.tick(at(0, 7, 30, 2));
        assert_eq!(alarm.state(), AlarmState::Ringing);
    }

    #[test]
    fn a_clock_set_forward_far_over_an_alarm_does_not_ring_it() {
        let (alarm, _, _) = alarm_clock();
        alarm.tick(at(0, 7, 29, 59));
        alarm.tick(at(0, 7, 45, 0));
        assert_eq!(alarm.state(), AlarmState::Waiting { next: Some(at(1, 7, 30, 0)) });
    }

    #[test]
    fn a_clock_set_back_over_an_alarm_that_rang_rings_it_again() {
        let (alarm, _, _) = alarm_clock();
        alarm.tick(at(0, 7, 30, 0));
        alarm.stop();
        alarm.tick(at(0, 7, 20, 0));
        alarm.tick(at(0, 7, 30, 0));
        assert_eq!(alarm.state(), AlarmState::Ringing);
    }

    #[test]
    fn an_alarm_passed_while_the_device_was_off_stays_silent() {
        let alarm = AlarmClock::new(Box::new(FakeAlarmSettingsStore::default()), Box::new(StubRinger::default()), Foreground::new(WEATHER));
        alarm.set_time_on(Weekday::Saturday, seven_thirty());
        alarm.switch_on();
        assert_eq!(alarm.light(), Level::OFF, "before any reading, the time is unknown");
        alarm.tick(at(0, 7, 30, 1));
        assert_eq!(alarm.state(), AlarmState::Waiting { next: Some(at(7, 7, 30, 0)) });
    }

    #[test]
    fn a_disabled_alarm_never_rings_and_disabling_stops_it() {
        let (alarm, ringer, _) = alarm_clock();
        alarm.switch_off();
        alarm.tick(at(0, 7, 30, 0));
        assert_eq!(alarm.state(), AlarmState::Waiting { next: None });

        alarm.switch_on();
        alarm.tick(at(1, 7, 30, 0));
        assert_eq!(alarm.state(), AlarmState::Ringing);
        alarm.switch_off();
        alarm.tick(at(1, 7, 30, 1));
        assert_eq!(alarm.state(), AlarmState::Waiting { next: None });
        assert_eq!(ringer.volume(), None);
    }

    #[test]
    fn a_time_set_or_switched_on_just_past_waits_for_next_week() {
        let (alarm, ringer, _) = alarm_clock();
        alarm.tick(at(0, 7, 30, 0));
        alarm.stop();
        alarm.tick(at(0, 7, 45, 0));
        alarm.set_time_on(Weekday::Saturday, TimeOfDay::new(7, 40));
        alarm.tick(at(0, 7, 45, 1));
        assert_eq!(alarm.state(), AlarmState::Waiting { next: Some(at(1, 7, 30, 0)) });

        alarm.switch_off();
        alarm.tick(at(1, 7, 29, 0));
        alarm.tick(at(1, 7, 35, 0));
        alarm.switch_on();
        alarm.tick(at(1, 7, 35, 1));
        assert_eq!(alarm.state(), AlarmState::Waiting { next: Some(at(7, 7, 40, 0)) });
        assert_eq!(ringer.volume(), None);
    }

    #[test]
    fn the_light_rises_over_the_half_hour_before_and_stays_on_until_stopped() {
        let (alarm, _, _) = alarm_clock();
        alarm.tick(at(0, 6, 59, 59));
        assert_eq!(alarm.light(), Level::OFF);
        alarm.tick(at(0, 7, 15, 0));
        assert_eq!(alarm.light(), Level::percent(25));
        alarm.tick(at(0, 7, 30, 0));
        alarm.snooze();
        assert_eq!(alarm.light(), Level::percent(100));
        alarm.stop();
        assert_eq!(alarm.light(), Level::OFF);
    }

    #[test]
    fn the_light_takes_the_minutes_and_the_brightness_chosen() {
        let (alarm, _, _) = alarm_clock();
        alarm.set_wake_up_light(WakeUpLight::default().with_minutes(10).unwrap().with_brightness_percent(40).unwrap());
        alarm.tick(at(0, 7, 20, 0));
        assert_eq!(alarm.light(), Level::OFF);
        alarm.tick(at(0, 7, 25, 0));
        assert_eq!(alarm.light(), Level::percent(10));
        alarm.tick(at(0, 7, 30, 0));
        assert_eq!(alarm.light(), Level::percent(40));
    }

    #[test]
    fn without_a_wake_up_light_the_alarm_rings_in_the_dark() {
        let (alarm, ringer, _) = alarm_clock();
        alarm.set_wake_up_light(WakeUpLight::default().with_minutes(0).unwrap());
        alarm.tick(at(0, 7, 29, 59));
        assert_eq!(alarm.light(), Level::OFF);
        alarm.tick(at(0, 7, 30, 0));
        assert_eq!(alarm.light(), Level::OFF);
        assert!(ringer.volume().is_some());
    }

    #[test]
    fn the_light_shown_goes_out_when_done_or_when_the_alarm_is_stopped() {
        let (alarm, _, _) = alarm_clock();
        alarm.show_light();
        assert_eq!(alarm.light(), Level::percent(100));
        alarm.stop_showing_light();
        assert_eq!(alarm.light(), Level::OFF);

        alarm.tick(at(0, 7, 29, 59));
        alarm.show_light();
        alarm.tick(at(0, 7, 30, 0));
        alarm.stop();
        assert_eq!(alarm.light(), Level::OFF);
    }

    #[test]
    fn it_rings_the_ringtone_chosen() {
        let (alarm, ringer, _) = alarm_clock();
        assert_eq!(alarm.ringtone(), Ringtone::Chime);
        assert_eq!(alarm.ringtones(), [Ringtone::Chime, zen()]);
        alarm.set_ringtone(zen());
        alarm.tick(at(0, 7, 30, 0));
        assert_eq!(ringer.ringtone(), Some(zen()));
    }

    #[test]
    fn a_preview_plays_softly_each_ringtone_chosen_until_it_ends() {
        let (alarm, ringer, _) = alarm_clock();
        let revision = alarm.revision();
        alarm.preview();
        assert_eq!(ringer.ringtone(), Some(Ringtone::Chime));
        assert_eq!(ringer.volume(), Some(PREVIEW_VOLUME.as_percent()));
        alarm.set_ringtone(zen());
        assert_eq!(ringer.ringtone(), Some(zen()));
        assert_ne!(alarm.revision(), revision);
        alarm.tick(at(0, 6, 0, 1));
        assert_eq!(ringer.volume(), Some(PREVIEW_VOLUME.as_percent()));
        alarm.end_preview();
        assert_eq!(ringer.volume(), None);
    }

    #[test]
    fn the_alarm_takes_over_a_preview_and_it_does_not_come_back() {
        let (alarm, ringer, _) = alarm_clock();
        alarm.tick(at(0, 7, 29, 59));
        alarm.preview();
        alarm.tick(at(0, 7, 30, 0));
        assert_eq!(ringer.volume(), Some(FIRST_PERCENT));
        alarm.stop();
        alarm.tick(at(0, 7, 30, 1));
        assert_eq!(ringer.volume(), None);
        alarm.preview();
        alarm.tick(at(0, 7, 30, 2));
        assert_eq!(ringer.volume(), Some(PREVIEW_VOLUME.as_percent()), "waiting again, a preview may start");
    }

    #[test]
    fn ringing_there_is_no_preview() {
        let (alarm, ringer, _) = alarm_clock();
        alarm.tick(at(0, 7, 30, 0));
        alarm.preview();
        alarm.tick(at(0, 7, 30, 30));
        assert_eq!(ringer.volume(), Some(55));
    }

    #[test]
    fn the_settings_are_kept_on_every_change_and_come_back() {
        let store = FakeAlarmSettingsStore::default();
        let foreground = Foreground::new(WEATHER);
        let alarm = AlarmClock::new(Box::new(store.clone()), Box::new(StubRinger::default()), foreground.clone());
        alarm.set_time_on(Weekday::Tuesday, TimeOfDay::new(6, 0));
        alarm.switch_on();
        alarm.set_ringtone(zen());
        alarm.set_volume(Volume::percent(35));
        alarm.set_update_volume(Volume::percent(45));
        let light = WakeUpLight::default().longer_by(2);
        alarm.set_wake_up_light(light);
        let again = AlarmClock::new(Box::new(store), Box::new(StubRinger::default()), foreground);
        assert_eq!(again.schedule(), alarm.schedule());
        assert!(again.schedule().enabled);
        assert_eq!((again.ringtone(), again.wake_up_light()), (zen(), light));
        assert_eq!((again.volume(), again.update_volume()), (Volume::percent(35), Some(Volume::percent(45))));
    }
}
