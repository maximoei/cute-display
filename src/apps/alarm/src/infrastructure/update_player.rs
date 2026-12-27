use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use domain::files::Files;
use domain::sound::{Samples, Sound, Volume};
use sound_files::{Recording, SharedFiles, VolumeKnob};

use crate::domain::morning_update::UpdatePlayer;
use crate::infrastructure::prepared_update::UPDATE_SOUND;

pub struct SoundUpdatePlayer {
    sound: Box<dyn Sound>,
    files: SharedFiles,
    volume: Volume,
    playing: Arc<AtomicBool>,
}

impl SoundUpdatePlayer {
    pub fn new(sound: Box<dyn Sound>, files: Box<dyn Files>, volume: Volume) -> Self {
        Self { sound, files: SharedFiles::new(files), volume, playing: Arc::default() }
    }
}

impl UpdatePlayer for SoundUpdatePlayer {
    fn play(&mut self) {
        let recording = Recording::once(Box::new(self.files.clone()), UPDATE_SOUND.into(), self.sound.sample_rate_hz());
        let volume = VolumeKnob::default();
        volume.turn_to(self.volume);
        self.playing = Arc::new(AtomicBool::new(true));
        let samples = UntilDropped { samples: volume.applied_to(Box::new(recording)), playing: Arc::clone(&self.playing) };
        self.sound.play(Box::new(samples));
    }

    /// Only its own sound: another one may have taken the speaker.
    fn silence(&mut self) {
        if self.is_playing() {
            self.sound.stop();
        }
    }

    fn is_playing(&self) -> bool {
        self.playing.load(Ordering::Relaxed)
    }
}

/// The speaker drops the samples when they end, and when another sound or a stop cuts them
/// short.
struct UntilDropped {
    samples: Samples,
    playing: Arc<AtomicBool>,
}

impl Iterator for UntilDropped {
    type Item = i16;

    fn next(&mut self) -> Option<i16> {
        self.samples.next()
    }
}

impl Drop for UntilDropped {
    fn drop(&mut self) {
        self.playing.store(false, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use domain_testing::files::FakeFiles;

    use super::*;

    #[derive(Clone, Default)]
    struct StubSound {
        playing: Arc<Mutex<Option<Samples>>>,
        stops: Arc<Mutex<u32>>,
    }

    impl Sound for StubSound {
        fn sample_rate_hz(&self) -> u32 {
            44_100
        }
        fn play(&mut self, samples: Samples) {
            *self.playing.lock().unwrap() = Some(samples);
        }
        fn stop(&mut self) {
            *self.stops.lock().unwrap() += 1;
            *self.playing.lock().unwrap() = None;
        }
    }

    #[test]
    fn it_plays_until_the_speaker_is_done_with_it_and_silences_only_itself() {
        let sound = StubSound::default();
        let mut player = SoundUpdatePlayer::new(Box::new(sound.clone()), Box::new(FakeFiles::default()), Volume::percent(50));
        player.silence();
        assert!(!player.is_playing());
        assert_eq!(*sound.stops.lock().unwrap(), 0);

        player.play();
        assert!(player.is_playing());
        player.silence();
        assert!(!player.is_playing());
        assert_eq!(*sound.stops.lock().unwrap(), 1);

        player.play();
        *sound.playing.lock().unwrap() = None;
        assert!(!player.is_playing(), "ended by itself");
    }
}
