use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use domain::files::Files;
use domain::sound::{Samples, Sound, Volume};
use sound_files::{Chime, Recording, SharedFiles, VolumeKnob};

use crate::domain::morning_update::UpdatePlayer;
use crate::infrastructure::prepared_update::UPDATE_SOUND;

pub struct SoundUpdatePlayer {
    sound: Box<dyn Sound>,
    files: SharedFiles,
    volume: VolumeKnob,
    playing: Arc<AtomicBool>,
}

impl SoundUpdatePlayer {
    pub fn new(sound: Box<dyn Sound>, files: Box<dyn Files>) -> Self {
        Self { sound, files: SharedFiles::new(files), volume: VolumeKnob::default(), playing: Arc::default() }
    }

    fn has_a_recording(&self) -> bool {
        matches!(self.files.read_bytes(UPDATE_SOUND, 0, 1), Ok(Some(start)) if !start.is_empty())
    }

    fn recording(&self) -> Samples {
        Box::new(Recording::once(Box::new(self.files.clone()), UPDATE_SOUND.into(), self.sound.sample_rate_hz()))
    }

    fn chime_once(&self) -> Samples {
        let chime = Chime::new(self.sound.sample_rate_hz());
        let phrase = chime.phrase_samples();
        Box::new(chime.take(phrase))
    }

    fn start(&mut self, samples: Samples) {
        self.playing = Arc::new(AtomicBool::new(true));
        let samples = UntilDropped { samples: self.volume.applied_to(samples), playing: Arc::clone(&self.playing) };
        self.sound.play(Box::new(samples));
    }
}

impl UpdatePlayer for SoundUpdatePlayer {
    fn play(&mut self) {
        self.start(self.recording());
    }

    fn preview(&mut self) {
        self.start(if self.has_a_recording() { self.recording() } else { self.chime_once() });
    }

    fn turn_to(&mut self, volume: Volume) {
        self.volume.turn_to(volume);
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

    impl StubSound {
        fn peak(&self) -> i16 {
            self.playing.lock().unwrap().as_mut().unwrap().take(5_000).map(i16::saturating_abs).max().unwrap()
        }
    }

    #[test]
    fn a_preview_without_a_recording_is_the_chime_once_and_follows_the_volume() {
        let sound = StubSound::default();
        let mut player = SoundUpdatePlayer::new(Box::new(sound.clone()), Box::new(FakeFiles::default()));
        player.turn_to(Volume::percent(100));
        player.preview();
        let loud = sound.peak();
        player.turn_to(Volume::percent(10));
        let soft = sound.peak();
        assert!(soft > 0 && soft <= loud / 9, "{soft} after {loud}");
        let left = sound.playing.lock().unwrap().take().unwrap().count();
        assert!(left < Chime::new(44_100).phrase_samples());
    }

    #[test]
    fn a_preview_plays_the_last_recording() {
        let speech = include_bytes!("../../../../libs/sound_files/testdata/a1000-mono-22050.mp3");
        let files = FakeFiles::default();
        files.write_bytes(UPDATE_SOUND, speech).unwrap();
        let (previewed, played) = (StubSound::default(), StubSound::default());
        let start_of = |sound: &StubSound| sound.playing.lock().unwrap().take().unwrap().take(5_000).collect::<Vec<_>>();
        let mut player = SoundUpdatePlayer::new(Box::new(previewed.clone()), Box::new(files.clone()));
        player.turn_to(Volume::percent(100));
        player.preview();
        let mut morning = SoundUpdatePlayer::new(Box::new(played.clone()), Box::new(files));
        morning.turn_to(Volume::percent(100));
        morning.play();
        let heard = start_of(&previewed);
        assert!(heard.iter().any(|sample| *sample != 0));
        assert_eq!(heard, start_of(&played));
    }

    #[test]
    fn it_plays_until_the_speaker_is_done_with_it_and_silences_only_itself() {
        let sound = StubSound::default();
        let mut player = SoundUpdatePlayer::new(Box::new(sound.clone()), Box::new(FakeFiles::default()));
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
