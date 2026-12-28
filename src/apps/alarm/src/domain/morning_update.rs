//! A spoken update that something on the network (Home Assistant) prepares for each alarm.
//! The clock says when its next alarm is, fetches the sound just before it, and plays it
//! once when a person stops the alarm. Whatever fails here, the alarm rings as usual.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use domain::fetch::Unavailable;
use domain::sound::Volume;
use domain::time::LocalTime;

/// The sound is prepared a few minutes before the alarm, so it is not there earlier.
pub const FETCH_AHEAD: Duration = Duration::from_secs(2 * 60);
pub const FETCH_AGAIN_AFTER: Duration = Duration::from_secs(20);
/// An alarm that a person is setting changes at each step of the wheel.
pub const SETTLES_IN: Duration = Duration::from_secs(10);
pub const REPORT_AGAIN_AFTER: Duration = Duration::from_secs(5 * 60);

pub trait UpdateSource: Send {
    /// Says when the next alarm rings; `None` when no alarm is due.
    fn report(&mut self, next_alarm: Option<LocalTime>) -> Result<(), Unavailable>;
    /// Keeps the sound made for this alarm, for the player.
    fn fetch(&mut self, alarm: LocalTime) -> Result<(), Unavailable>;
}

pub trait UpdatePlayer: Send {
    /// Plays the sound last fetched, once.
    fn play(&mut self);
    /// Plays something at the volume of the update, also when no sound was fetched yet.
    fn preview(&mut self);
    /// Also changes the volume of what plays.
    fn turn_to(&mut self, volume: Volume);
    fn silence(&mut self);
    fn is_playing(&self) -> bool;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sound {
    None,
    Wanted { alarm: LocalTime },
    Ready { alarm: LocalTime },
}

impl Sound {
    fn is_for(self, wanted: LocalTime) -> bool {
        matches!(self, Self::Wanted { alarm } | Self::Ready { alarm } if alarm == wanted)
    }
}

/// `None` inside is no alarm due. The time it was first seen at tells when it has settled.
#[derive(Clone, Copy, Debug)]
struct NextAlarm {
    alarm: Option<LocalTime>,
    since: Instant,
}

struct State {
    next: Option<NextAlarm>,
    reported: Option<Option<LocalTime>>,
    last_report: Option<Instant>,
    sound: Sound,
    last_fetch: Option<Instant>,
    volume: Volume,
    player: Box<dyn UpdatePlayer>,
}

#[derive(Clone)]
pub struct MorningUpdate {
    state: Arc<Mutex<State>>,
    source: Arc<Mutex<Box<dyn UpdateSource>>>,
}

impl MorningUpdate {
    pub fn new(source: Box<dyn UpdateSource>, mut player: Box<dyn UpdatePlayer>, volume: Volume) -> Self {
        player.turn_to(volume);
        let state = State { next: None, reported: None, last_report: None, sound: Sound::None, last_fetch: None, volume, player };
        Self { state: Arc::new(Mutex::new(state)), source: Arc::new(Mutex::new(source)) }
    }

    /// `woken` when a person has just stopped the alarm.
    pub fn tick(&self, now: Instant, local: LocalTime, next_alarm: Option<LocalTime>, woken: bool) {
        let mut state = self.lock();
        if state.next.is_none_or(|next| next.alarm != next_alarm) {
            state.next = Some(NextAlarm { alarm: next_alarm, since: now });
            state.last_report = None;
        }
        if let Some(alarm) = next_alarm {
            let ahead = alarm.seconds_since_epoch() - local.seconds_since_epoch();
            if ahead <= FETCH_AHEAD.as_secs() as i64 && !state.sound.is_for(alarm) {
                state.sound = Sound::Wanted { alarm };
                state.last_fetch = None;
            }
        }
        if woken {
            if let Sound::Ready { .. } = state.sound {
                state.player.play();
            }
            state.sound = Sound::None;
        }
    }

    pub fn is_playing(&self) -> bool {
        self.lock().player.is_playing()
    }

    pub fn volume(&self) -> Volume {
        self.lock().volume
    }

    pub fn turn_to(&self, volume: Volume) {
        let mut state = self.lock();
        state.volume = volume;
        state.player.turn_to(volume);
    }

    /// Starts nothing over what already plays.
    pub fn preview(&self) {
        let mut state = self.lock();
        if !state.player.is_playing() {
            state.player.preview();
        }
    }

    pub fn silence(&self) {
        self.lock().player.silence();
    }

    pub fn fetch_due(&self, now: Instant) -> bool {
        let state = self.lock();
        state.report_due(now).is_some() || state.sound_due(now).is_some()
    }

    /// The sound first: it is the one that cannot wait.
    pub fn fetch(&self, now: Instant) {
        self.fetch_sound(now);
        self.report(now);
    }

    fn fetch_sound(&self, now: Instant) {
        let Some(alarm) = self.lock().sound_due(now) else { return };
        self.lock().last_fetch = Some(now);
        let fetched = self.lock_source().fetch(alarm);
        let mut state = self.lock();
        match fetched {
            Ok(()) if state.sound == (Sound::Wanted { alarm }) => state.sound = Sound::Ready { alarm },
            Ok(()) => {}
            Err(unavailable) => log::warn!("morning update: {unavailable}"),
        }
    }

    fn report(&self, now: Instant) {
        let Some(alarm) = self.lock().report_due(now) else { return };
        self.lock().last_report = Some(now);
        match self.lock_source().report(alarm) {
            Ok(()) => self.lock().reported = Some(alarm),
            Err(unavailable) => log::warn!("morning update: next alarm not reported: {unavailable}"),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn lock_source(&self) -> MutexGuard<'_, Box<dyn UpdateSource>> {
        self.source.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl State {
    fn report_due(&self, now: Instant) -> Option<Option<LocalTime>> {
        let next = self.next?;
        let settled = now.saturating_duration_since(next.since) >= SETTLES_IN;
        let due = self.reported != Some(next.alarm) && settled && has_passed(self.last_report, REPORT_AGAIN_AFTER, now);
        due.then_some(next.alarm)
    }

    fn sound_due(&self, now: Instant) -> Option<LocalTime> {
        match self.sound {
            Sound::Wanted { alarm } if has_passed(self.last_fetch, FETCH_AGAIN_AFTER, now) => Some(alarm),
            _ => None,
        }
    }
}

fn has_passed(last: Option<Instant>, wait: Duration, now: Instant) -> bool {
    last.is_none_or(|last| now.saturating_duration_since(last) >= wait)
}

#[cfg(test)]
mod tests {
    use domain::calendar::Date;
    use domain::time::TimeOfDay;

    use super::*;

    #[derive(Default)]
    struct Script {
        reported: Vec<Option<LocalTime>>,
        fetched: Vec<LocalTime>,
        offline: bool,
        played: u32,
        previewed: u32,
        playing: bool,
        volume: Option<Volume>,
    }

    #[derive(Clone, Default)]
    struct StubHome(Arc<Mutex<Script>>);

    impl StubHome {
        fn answer(&self) -> Result<(), Unavailable> {
            if self.0.lock().unwrap().offline { Err(Unavailable("offline".into())) } else { Ok(()) }
        }
    }

    impl UpdateSource for StubHome {
        fn report(&mut self, next_alarm: Option<LocalTime>) -> Result<(), Unavailable> {
            self.0.lock().unwrap().reported.push(next_alarm);
            self.answer()
        }
        fn fetch(&mut self, alarm: LocalTime) -> Result<(), Unavailable> {
            self.0.lock().unwrap().fetched.push(alarm);
            self.answer()
        }
    }

    impl UpdatePlayer for StubHome {
        fn play(&mut self) {
            let mut script = self.0.lock().unwrap();
            script.played += 1;
            script.playing = true;
        }
        fn preview(&mut self) {
            let mut script = self.0.lock().unwrap();
            script.previewed += 1;
            script.playing = true;
        }
        fn turn_to(&mut self, volume: Volume) {
            self.0.lock().unwrap().volume = Some(volume);
        }
        fn silence(&mut self) {
            self.0.lock().unwrap().playing = false;
        }
        fn is_playing(&self) -> bool {
            self.0.lock().unwrap().playing
        }
    }

    fn at(hour: u8, minute: u8) -> LocalTime {
        LocalTime { date: Date::new(2026, 12, 28).unwrap(), time_of_day: TimeOfDay::new(hour, minute).unwrap(), second: 0 }
    }

    struct Bench {
        update: MorningUpdate,
        home: StubHome,
        start: Instant,
        next: Option<LocalTime>,
    }

    impl Bench {
        fn with_alarm_at(next: LocalTime) -> Self {
            let home = StubHome::default();
            let update = MorningUpdate::new(Box::new(home.clone()), Box::new(home.clone()), Volume::percent(70));
            Self { update, home, start: Instant::now(), next: Some(next) }
        }

        fn instant(&self, local: LocalTime) -> Instant {
            let since_midnight = local.seconds_since_epoch() - at(0, 0).seconds_since_epoch();
            self.start + Duration::from_secs(u64::try_from(since_midnight).unwrap())
        }

        /// One turn of the service, then of the network.
        fn turn(&self, local: LocalTime, woken: bool) {
            let now = self.instant(local);
            self.update.tick(now, local, self.next, woken);
            if self.update.fetch_due(now) {
                self.update.fetch(now);
            }
        }

        fn script(&self) -> MutexGuard<'_, Script> {
            self.home.0.lock().unwrap()
        }
    }

    fn after(local: LocalTime, seconds: i64) -> LocalTime {
        LocalTime::from_seconds_since_epoch(local.seconds_since_epoch() + seconds)
    }

    #[test]
    fn the_next_alarm_is_reported_once_it_has_settled_and_again_when_it_changes() {
        let mut bench = Bench::with_alarm_at(at(7, 0));
        bench.turn(at(1, 0), false);
        assert!(bench.script().reported.is_empty(), "still being set");
        bench.next = Some(at(7, 20));
        bench.turn(after(at(1, 0), 5), false);
        bench.turn(after(at(1, 0), 14), false);
        assert!(bench.script().reported.is_empty(), "the wait starts again");
        bench.turn(after(at(1, 0), 15), false);
        bench.turn(at(2, 0), false);
        assert_eq!(bench.script().reported, [Some(at(7, 20))]);
        bench.next = None;
        bench.turn(at(3, 0), false);
        bench.turn(at(3, 1), false);
        assert_eq!(bench.script().reported, [Some(at(7, 20)), None], "switched off");
    }

    #[test]
    fn a_report_that_failed_is_sent_again_five_minutes_later() {
        let bench = Bench::with_alarm_at(at(7, 0));
        bench.script().offline = true;
        bench.turn(at(1, 0), false);
        bench.turn(at(1, 1), false);
        bench.turn(at(1, 5), false);
        assert_eq!(bench.script().reported.len(), 1);
        bench.script().offline = false;
        bench.turn(at(1, 6), false);
        bench.turn(at(1, 30), false);
        assert_eq!(bench.script().reported.len(), 2);
    }

    #[test]
    fn the_sound_is_fetched_two_minutes_before_and_plays_once_when_the_alarm_is_stopped() {
        let mut bench = Bench::with_alarm_at(at(7, 0));
        bench.turn(at(6, 57), false);
        assert!(bench.script().fetched.is_empty());
        bench.turn(at(6, 58), false);
        bench.turn(at(6, 59), false);
        assert_eq!(bench.script().fetched, [at(7, 0)]);
        bench.next = Some(after(at(7, 0), 86_400));
        bench.turn(at(7, 1), false);
        assert_eq!(bench.script().played, 0, "it rings");
        bench.turn(at(7, 10), true);
        assert!(bench.update.is_playing());
        bench.turn(at(7, 11), true);
        assert_eq!(bench.script().played, 1);
        bench.update.silence();
        assert!(!bench.update.is_playing());
    }

    #[test]
    fn a_sound_not_ready_is_asked_for_again_while_the_alarm_rings_and_never_plays_late() {
        let mut bench = Bench::with_alarm_at(at(7, 0));
        bench.script().offline = true;
        bench.turn(at(6, 58), false);
        bench.turn(after(at(6, 58), 10), false);
        assert_eq!(bench.script().fetched.len(), 1);
        bench.turn(after(at(6, 58), 20), false);
        assert_eq!(bench.script().fetched.len(), 2);
        bench.next = None;
        bench.turn(at(7, 1), false);
        assert_eq!(bench.script().fetched, [at(7, 0); 3]);
        bench.turn(at(7, 2), true);
        bench.script().offline = false;
        bench.turn(at(7, 3), false);
        assert_eq!(bench.script().fetched.len(), 3);
        assert_eq!(bench.script().played, 0);
    }

    #[test]
    fn it_plays_at_its_volume_and_a_preview_does_not_start_over() {
        let bench = Bench::with_alarm_at(at(7, 0));
        assert_eq!(bench.script().volume, Some(Volume::percent(70)));
        bench.update.preview();
        bench.update.turn_to(Volume::percent(20));
        bench.update.preview();
        assert_eq!(bench.script().volume, Some(Volume::percent(20)));
        assert_eq!(bench.script().previewed, 1);
        bench.update.silence();
        bench.update.preview();
        assert_eq!((bench.update.volume(), bench.script().previewed), (Volume::percent(20), 2));
    }

    #[test]
    fn yesterdays_sound_does_not_play_today() {
        let mut bench = Bench::with_alarm_at(at(7, 0));
        bench.turn(at(6, 58), false);
        bench.script().offline = true;
        bench.next = Some(at(9, 0));
        bench.turn(at(8, 58), false);
        bench.turn(at(9, 1), true);
        assert_eq!(bench.script().played, 0);
    }
}
