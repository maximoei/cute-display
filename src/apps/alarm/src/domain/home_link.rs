//! Keeps the alarms the same on the clock and in a home automation server (Home Assistant).
//! The clock is the one that asks, because its network is not always on: it says what its
//! alarms are, and the answer holds what was changed over there. The clock's alarms are the
//! real ones, so they ring whether or not the server answers.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use domain::calendar::Weekday;
use domain::fetch::Unavailable;
use domain::time::{LocalTime, TimeOfDay};

use crate::domain::alarm_clock::{AlarmClock, AlarmSchedule};

/// Shorter than the time the network stays joined, so that the clock does not join it anew
/// each time.
pub const ASK_EVERY: Duration = Duration::from_secs(30);
pub const ASK_AGAIN_AFTER_FAILURE: Duration = Duration::from_secs(2 * 60);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlarmReport {
    pub schedule: AlarmSchedule,
    pub next_alarm: Option<LocalTime>,
    /// The last change taken over, so that the server stops sending it.
    pub applied: Option<ChangeId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeId(pub String);

/// Holds only what was changed, so that the rest of what a person set on the clock stays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlarmChange {
    pub id: ChangeId,
    pub enabled: Option<bool>,
    pub times: Vec<(Weekday, Option<TimeOfDay>)>,
}

pub trait Home: Send {
    /// `None` when nothing was changed over there.
    fn exchange(&mut self, report: &AlarmReport) -> Result<Option<AlarmChange>, Unavailable>;
}

#[derive(Default)]
struct State {
    /// Before the clock has the time, it cannot say when the next alarm is.
    has_time: bool,
    ask_at: Option<Instant>,
    applied: Option<ChangeId>,
}

pub struct HomeLink {
    alarm: AlarmClock,
    state: Mutex<State>,
    home: Mutex<Box<dyn Home>>,
}

impl HomeLink {
    pub fn new(alarm: AlarmClock, home: Box<dyn Home>) -> Arc<Self> {
        Arc::new(Self { alarm, state: Mutex::default(), home: Mutex::new(home) })
    }

    pub fn has_time(&self) {
        self.lock().has_time = true;
    }

    pub fn fetch_due(&self, now: Instant) -> bool {
        let state = self.lock();
        state.has_time && state.ask_at.is_none_or(|at| now >= at)
    }

    pub fn fetch(&self, now: Instant) {
        if !self.fetch_due(now) {
            return;
        }
        let applied = self.lock().applied.clone();
        let report = AlarmReport { schedule: self.alarm.schedule(), next_alarm: self.alarm.next_alarm(), applied };
        let answer = self.home.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).exchange(&report);
        let wait = match answer {
            Ok(Some(change)) if Some(&change.id) != report.applied.as_ref() => {
                self.alarm.take_over(&change);
                self.lock().applied = Some(change.id);
                Duration::ZERO
            }
            Ok(_) => ASK_EVERY,
            Err(unavailable) => {
                log::warn!("home: alarms not exchanged: {unavailable}");
                ASK_AGAIN_AFTER_FAILURE
            }
        };
        self.lock().ask_at = Some(now + wait);
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use domain::apps::{AppId, Foreground};
    use domain::calendar::Date;

    use super::*;
    use crate::domain::alarm_clock::{AlarmSettings, AlarmSettingsStore, AlarmState, Ringer, Ringtone, Volume};

    struct DummyStore;

    impl AlarmSettingsStore for DummyStore {
        fn load(&mut self) -> Option<AlarmSettings> {
            None
        }
        fn save(&mut self, _: &AlarmSettings) {}
    }

    struct DummyRinger;

    impl Ringer for DummyRinger {
        fn recordings(&self) -> Vec<String> {
            Vec::new()
        }
        fn ring(&mut self, _: &Ringtone, _: Volume) {}
        fn silence(&mut self) {}
    }

    #[derive(Clone)]
    struct StubHome {
        answer: Arc<Mutex<Result<Option<AlarmChange>, Unavailable>>>,
        reports: Arc<Mutex<Vec<AlarmReport>>>,
    }

    impl StubHome {
        fn answers(&self, answer: Result<Option<AlarmChange>, Unavailable>) {
            *self.answer.lock().unwrap() = answer;
        }
        fn reports(&self) -> Vec<AlarmReport> {
            self.reports.lock().unwrap().clone()
        }
    }

    impl Home for StubHome {
        fn exchange(&mut self, report: &AlarmReport) -> Result<Option<AlarmChange>, Unavailable> {
            self.reports.lock().unwrap().push(report.clone());
            self.answer.lock().unwrap().clone()
        }
    }

    fn monday_at(hour: u8, minute: u8) -> LocalTime {
        LocalTime { date: Date::new(2026, 12, 28).unwrap(), time_of_day: TimeOfDay::new(hour, minute).unwrap(), second: 0 }
    }

    fn change(id: &str, enabled: Option<bool>, times: &[(Weekday, Option<TimeOfDay>)]) -> AlarmChange {
        AlarmChange { id: ChangeId(id.into()), enabled, times: times.to_vec() }
    }

    fn linked() -> (Arc<HomeLink>, AlarmClock, StubHome, Instant) {
        let alarm = AlarmClock::new(Box::new(DummyStore), Box::new(DummyRinger), Foreground::new(AppId::new("weather")));
        alarm.set_time_on(Weekday::Monday, TimeOfDay::new(7, 0));
        alarm.set_time_on(Weekday::Tuesday, TimeOfDay::new(7, 0));
        alarm.switch_on();
        alarm.tick(monday_at(6, 0));
        let home = StubHome { answer: Arc::new(Mutex::new(Ok(None))), reports: Arc::default() };
        let link = HomeLink::new(alarm.clone(), Box::new(home.clone()));
        link.has_time();
        (link, alarm, home, Instant::now())
    }

    #[test]
    fn it_reports_the_alarms_every_half_minute() {
        let (link, alarm, home, start) = linked();
        link.fetch(start);
        link.fetch(start + ASK_EVERY - Duration::from_secs(1));
        assert_eq!(home.reports(), [AlarmReport { schedule: alarm.schedule(), next_alarm: Some(monday_at(7, 0)), applied: None }]);
        alarm.set_time_on(Weekday::Monday, TimeOfDay::new(7, 20));
        link.fetch(start + ASK_EVERY);
        assert_eq!(home.reports()[1].next_alarm, Some(monday_at(7, 20)));
    }

    #[test]
    fn it_waits_for_the_time() {
        let (_, alarm, home, start) = linked();
        let link = HomeLink::new(alarm, Box::new(home));
        assert!(!link.fetch_due(start));
        link.has_time();
        assert!(link.fetch_due(start));
    }

    #[test]
    fn a_change_leaves_the_other_days_and_is_confirmed_at_once() {
        let (link, alarm, home, start) = linked();
        home.answers(Ok(Some(change("a1", None, &[(Weekday::Monday, None), (Weekday::Friday, TimeOfDay::new(8, 15))]))));
        link.fetch(start);
        let schedule = alarm.schedule();
        assert!(schedule.enabled);
        assert_eq!(schedule.time_on(Weekday::Monday), None);
        assert_eq!(schedule.time_on(Weekday::Tuesday), TimeOfDay::new(7, 0));
        assert_eq!(schedule.time_on(Weekday::Friday), TimeOfDay::new(8, 15));
        assert!(link.fetch_due(start));
        home.answers(Ok(None));
        link.fetch(start);
        assert_eq!(home.reports()[1], AlarmReport { schedule, next_alarm: alarm.next_alarm(), applied: Some(ChangeId("a1".into())) });
        assert!(!link.fetch_due(start));
    }

    #[test]
    fn a_change_sent_twice_does_not_undo_what_was_set_on_the_clock_since() {
        let (link, alarm, home, start) = linked();
        home.answers(Ok(Some(change("a1", None, &[(Weekday::Monday, TimeOfDay::new(6, 0))]))));
        link.fetch(start);
        alarm.set_time_on(Weekday::Monday, TimeOfDay::new(9, 0));
        link.fetch(start);
        assert_eq!(alarm.schedule().time_on(Weekday::Monday), TimeOfDay::new(9, 0));
        assert!(!link.fetch_due(start), "a server that repeats itself is not asked without pause");
    }

    #[test]
    fn switched_off_from_afar_a_ringing_alarm_stops() {
        let (link, alarm, home, start) = linked();
        alarm.tick(monday_at(7, 0));
        assert_eq!(alarm.state(), AlarmState::Ringing);
        home.answers(Ok(Some(change("a1", Some(false), &[]))));
        link.fetch(start);
        assert_eq!(alarm.state(), AlarmState::Waiting { next: None });
        assert!(!alarm.schedule().enabled);
    }

    #[test]
    fn a_new_time_leaves_a_ringing_alarm_ringing() {
        let (link, alarm, home, start) = linked();
        alarm.tick(monday_at(7, 0));
        home.answers(Ok(Some(change("a1", Some(true), &[(Weekday::Tuesday, None)]))));
        link.fetch(start);
        assert_eq!(alarm.state(), AlarmState::Ringing);
    }

    #[test]
    fn without_an_answer_the_alarms_stay_and_it_asks_less_often() {
        let (link, alarm, home, start) = linked();
        let before = alarm.schedule();
        home.answers(Err(Unavailable("offline".into())));
        link.fetch(start);
        assert_eq!(alarm.schedule(), before);
        assert!(!link.fetch_due(start + ASK_EVERY));
        assert!(link.fetch_due(start + ASK_AGAIN_AFTER_FAILURE));
    }
}
