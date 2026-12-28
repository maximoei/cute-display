//! The light that comes up before the alarm. It rises with the square of the time, because
//! the eye sees a small change in a weak light as well as a large one in a strong light.

use std::time::Duration;

use domain::lighting::Level;

const MINUTES_STEP: u8 = 5;
const LONGEST_MINUTES: u8 = 60;
const BRIGHTNESS_STEP: u8 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WakeUpLight {
    minutes: u8,
    brightness_percent: u8,
}

impl Default for WakeUpLight {
    fn default() -> Self {
        Self { minutes: 30, brightness_percent: 100 }
    }
}

impl WakeUpLight {
    /// `None` for more than an hour. 0 minutes is no light.
    pub fn with_minutes(self, minutes: u8) -> Option<Self> {
        (minutes <= LONGEST_MINUTES).then_some(Self { minutes, ..self })
    }

    /// `None` unless `percent` is from 1 to 100.
    pub fn with_brightness_percent(self, percent: u8) -> Option<Self> {
        (1..=100).contains(&percent).then_some(Self { brightness_percent: percent, ..self })
    }

    pub fn is_off(self) -> bool {
        self.minutes == 0
    }

    pub fn minutes(self) -> u8 {
        self.minutes
    }

    pub fn brightness_percent(self) -> u8 {
        self.brightness_percent
    }

    pub fn longer_by(self, steps: i32) -> Self {
        Self { minutes: moved(self.minutes, steps, MINUTES_STEP, 0, LONGEST_MINUTES), ..self }
    }

    pub fn brighter_by(self, steps: i32) -> Self {
        Self { brightness_percent: moved(self.brightness_percent, steps, BRIGHTNESS_STEP, BRIGHTNESS_STEP, 100), ..self }
    }

    pub fn full(self) -> Level {
        if self.is_off() { Level::OFF } else { Level::percent(self.brightness_percent) }
    }

    pub fn level(self, before_alarm: Duration) -> Level {
        let rises_over = u64::from(self.minutes) * 60;
        let risen = rises_over.saturating_sub(before_alarm.as_secs());
        let full = u64::from(self.full().as_tenths_of_percent());
        let tenths = full * risen * risen / (rises_over * rises_over).max(1);
        Level::tenths_of_percent(u16::try_from(tenths).unwrap_or(u16::MAX))
    }
}

/// To the multiples of `step`, also from a value between two of them.
fn moved(value: u8, steps: i32, step: u8, least: u8, most: u8) -> u8 {
    let (value, step) = (i32::from(value), i32::from(step));
    let from = if steps > 0 { value.div_euclid(step) } else { -(-value).div_euclid(step) };
    let moved = if steps == 0 { value } else { from.saturating_add(steps).saturating_mul(step) };
    u8::try_from(moved.clamp(i32::from(least), i32::from(most))).unwrap_or(most)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minutes(minutes: u64) -> Duration {
        Duration::from_secs(minutes * 60)
    }

    fn light(minutes: u8, percent: u8) -> WakeUpLight {
        WakeUpLight::default().with_minutes(minutes).unwrap().with_brightness_percent(percent).unwrap()
    }

    #[test]
    fn it_rises_slowly_at_first_up_to_its_brightness() {
        let light = light(20, 80);
        assert_eq!(light.level(minutes(600)), Level::OFF);
        assert_eq!(light.level(minutes(20)), Level::OFF);
        assert_eq!(light.level(minutes(18)), Level::tenths_of_percent(8));
        assert_eq!(light.level(minutes(10)), Level::percent(20));
        assert_eq!(light.level(minutes(0)), Level::percent(80));
    }

    #[test]
    fn it_never_gets_weaker_as_the_alarm_comes() {
        let levels: Vec<Level> = (0..=3600).rev().map(|seconds| light(60, 100).level(Duration::from_secs(seconds))).collect();
        assert!(levels.is_sorted());
    }

    #[test]
    fn of_0_minutes_it_stays_off() {
        let off = light(0, 100);
        assert!(off.is_off());
        assert_eq!((off.level(minutes(0)), off.full()), (Level::OFF, Level::OFF));
    }

    #[test]
    fn the_steps_stop_at_both_ends() {
        let light = light(30, 50);
        assert_eq!(light.longer_by(1).minutes(), 35);
        assert_eq!((light.longer_by(-7).minutes(), light.longer_by(7).minutes()), (0, 60));
        assert_eq!(light.brighter_by(-1).brightness_percent(), 40);
        assert_eq!((light.brighter_by(-9).brightness_percent(), light.brighter_by(9).brightness_percent()), (10, 100));
    }

    #[test]
    fn a_value_between_two_steps_goes_to_the_nearest_on_that_side() {
        let light = light(12, 25);
        assert_eq!((light.longer_by(-1).minutes(), light.longer_by(1).minutes()), (10, 15));
        assert_eq!((light.brighter_by(-1).brightness_percent(), light.brighter_by(1).brightness_percent()), (20, 30));
        assert_eq!(light.longer_by(0), light);
    }

    #[test]
    fn more_than_an_hour_or_a_brightness_of_0_is_refused() {
        let light = WakeUpLight::default();
        assert_eq!((light.with_minutes(61), light.with_brightness_percent(0), light.with_brightness_percent(101)), (None, None, None));
    }
}
