const FINE_UP_TO: i32 = 10;
const COARSE_STEP: i32 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Volume(u8);

impl Volume {
    pub const fn percent(percent: u8) -> Self {
        Self(if percent > 100 { 100 } else { percent })
    }

    pub fn as_percent(self) -> u8 {
        self.0
    }

    /// In steps of 1 % up to 10 %, where the ear hears each of them, then of 5 %. Never
    /// down to silence.
    pub fn louder_by(self, steps: i32) -> Self {
        let percent = i32::from(self.0);
        let above_fine = percent - FINE_UP_TO;
        let step = match (above_fine > 0, steps) {
            (_, 0) => return self,
            (false, _) => percent,
            (true, 1..) => FINE_UP_TO + above_fine.div_euclid(COARSE_STEP),
            (true, _) => FINE_UP_TO - (-above_fine).div_euclid(COARSE_STEP),
        };
        let last_step = FINE_UP_TO + (100 - FINE_UP_TO) / COARSE_STEP;
        let step = step.saturating_add(steps).clamp(1, last_step);
        let louder = if step <= FINE_UP_TO { step } else { FINE_UP_TO + (step - FINE_UP_TO) * COARSE_STEP };
        Self::percent(u8::try_from(louder).unwrap_or(100))
    }
}

pub type Samples = Box<dyn Iterator<Item = i16> + Send>;

pub trait Sound: Send {
    fn sample_rate_hz(&self) -> u32;
    fn play(&mut self, samples: Samples);
    fn stop(&mut self);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turned(from: u8, steps: i32) -> u8 {
        Volume::percent(from).louder_by(steps).as_percent()
    }

    #[test]
    fn it_turns_in_small_steps_when_soft_and_larger_ones_when_loud() {
        assert_eq!((turned(4, 1), turned(4, -1)), (5, 3));
        assert_eq!((turned(9, 2), turned(15, -2)), (15, 9));
        assert_eq!((turned(70, 1), turned(70, -1)), (75, 65));
        assert_eq!(turned(70, 0), 70);
    }

    #[test]
    fn it_stops_at_both_ends_before_silence() {
        assert_eq!((turned(3, -9), turned(90, 9)), (1, 100));
        assert_eq!((turned(50, i32::MIN), turned(50, i32::MAX)), (1, 100));
    }

    #[test]
    fn a_volume_between_two_steps_goes_to_the_nearest_on_that_side() {
        assert_eq!((turned(72, 1), turned(72, -1)), (75, 70));
        assert_eq!((turned(12, 1), turned(12, -1)), (15, 10));
    }
}
