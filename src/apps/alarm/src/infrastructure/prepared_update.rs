use std::io::Read;

use conf_text::ConfText;
use domain::fetch::Unavailable;
use domain::files::Files;
use domain::internet::Internet;
use domain::sound::Volume;
use domain::time::LocalTime;

use crate::domain::morning_update::UpdateSource;

pub const UPDATE_CONF: &str = "morning-update.conf";
pub const UPDATE_SOUND: &str = "morning-update.mp3";
/// About two minutes of speech, held in memory while it arrives.
const MAX_SOUND_BYTES: u64 = 2 * 1024 * 1024;
const DEFAULT_VOLUME: Volume = Volume::percent(70);

const NEXT_ALARM: &str = "{next_alarm}";
const DATE: &str = "{date}";
const NO_ALARM: &str = "none";

/// Where the update comes from. `next_alarm_url` contains `{next_alarm}`, and `sound_url`
/// can contain `{date}`, the day of the alarm, so that an old sound is never taken for
/// today's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateConf {
    next_alarm_url: String,
    sound_url: String,
    pub volume: Volume,
}

impl UpdateConf {
    /// `None` when no update is set up.
    pub fn read(files: &dyn Files) -> Option<Self> {
        match files.read(UPDATE_CONF) {
            Ok(text) => Self::parse(&ConfText::parse(&text?)),
            Err(unavailable) => {
                log::warn!("morning update: {unavailable}");
                None
            }
        }
    }

    fn parse(conf: &ConfText) -> Option<Self> {
        let url = |key| conf.get(key).filter(|url| !url.is_empty()).map(String::from);
        let volume = conf.get("volume").and_then(|percent| percent.parse().ok()).map_or(DEFAULT_VOLUME, Volume::percent);
        Some(Self { next_alarm_url: url("next_alarm_url")?, sound_url: url("sound_url")?, volume })
    }

    fn report_url(&self, next_alarm: Option<LocalTime>) -> String {
        self.next_alarm_url.replace(NEXT_ALARM, &next_alarm.map_or_else(|| NO_ALARM.into(), iso))
    }

    fn sound_url(&self, alarm: LocalTime) -> String {
        self.sound_url.replace(DATE, &iso_date(alarm))
    }
}

pub struct PreparedUpdate {
    conf: UpdateConf,
    internet: Box<dyn Internet>,
    files: Box<dyn Files>,
}

impl PreparedUpdate {
    pub fn new(conf: UpdateConf, internet: Box<dyn Internet>, files: Box<dyn Files>) -> Self {
        Self { conf, internet, files }
    }
}

impl UpdateSource for PreparedUpdate {
    fn report(&mut self, next_alarm: Option<LocalTime>) -> Result<(), Unavailable> {
        self.internet.get(&self.conf.report_url(next_alarm)).map(drop)
    }

    fn fetch(&mut self, alarm: LocalTime) -> Result<(), Unavailable> {
        let mut sound = Vec::new();
        self.internet.fetch(&self.conf.sound_url(alarm), &mut |reader| {
            sound.clear();
            reader.take(MAX_SOUND_BYTES + 1).read_to_end(&mut sound).map_err(|e| Unavailable(e.to_string()))?;
            match sound.len() as u64 {
                0 => Err(Unavailable("the sound is empty".into())),
                1..=MAX_SOUND_BYTES => Ok(()),
                _ => Err(Unavailable(format!("the sound is larger than {MAX_SOUND_BYTES} bytes"))),
            }
        })?;
        self.files.write_bytes(UPDATE_SOUND, &sound)
    }
}

fn iso_date(time: LocalTime) -> String {
    format!("{:04}-{:02}-{:02}", time.date.year(), time.date.month(), time.date.day())
}

fn iso(time: LocalTime) -> String {
    format!("{}T{:02}:{:02}:{:02}", iso_date(time), time.time_of_day.hour(), time.time_of_day.minute(), time.second)
}

#[cfg(test)]
mod tests {
    use domain::calendar::Date;
    use domain::time::TimeOfDay;
    use domain_testing::files::FakeFiles;
    use domain_testing::internet::StubInternet;

    use super::*;

    const CONF: &str = "next_alarm_url = https://home/api/webhook/x?next_alarm={next_alarm}\nsound_url = https://home/local/{date}.mp3\n";

    fn alarm() -> LocalTime {
        LocalTime { date: Date::new(2027, 1, 4).unwrap(), time_of_day: TimeOfDay::new(7, 5).unwrap(), second: 0 }
    }

    fn update(internet: &StubInternet, files: &FakeFiles) -> PreparedUpdate {
        let conf = UpdateConf::read(&FakeFiles::with(UPDATE_CONF, CONF)).unwrap();
        PreparedUpdate::new(conf, Box::new(internet.clone()), Box::new(files.clone()))
    }

    #[test]
    fn without_both_addresses_there_is_no_update() {
        assert_eq!(UpdateConf::read(&FakeFiles::default()), None);
        assert_eq!(UpdateConf::read(&FakeFiles::with(UPDATE_CONF, "sound_url = https://home/x.mp3\n")), None);
    }

    #[test]
    fn the_volume_can_be_set() {
        let volume = |text: &str| UpdateConf::read(&FakeFiles::with(UPDATE_CONF, format!("{CONF}{text}"))).unwrap().volume;
        assert_eq!(volume("volume = 40\n"), Volume::percent(40));
        assert_eq!(volume(""), DEFAULT_VOLUME);
        assert_eq!(volume("volume = loud\n"), DEFAULT_VOLUME);
    }

    #[test]
    fn the_next_alarm_is_in_the_address_asked_for() {
        let internet = StubInternet::answering("");
        let mut update = update(&internet, &FakeFiles::default());
        update.report(Some(alarm())).unwrap();
        update.report(None).unwrap();
        let address = "https://home/api/webhook/x?next_alarm=";
        assert_eq!(internet.asked(), [format!("{address}2027-01-04T07:05:00"), format!("{address}none")]);
    }

    #[test]
    fn the_sound_of_the_alarms_day_is_kept() {
        let internet = StubInternet::answering([0xff, 0xfb, 0x90]);
        let files = FakeFiles::default();
        update(&internet, &files).fetch(alarm()).unwrap();
        assert_eq!(internet.asked(), ["https://home/local/2027-01-04.mp3"]);
        assert_eq!(files.file(UPDATE_SOUND), Some(vec![0xff, 0xfb, 0x90]));
    }

    #[test]
    fn an_empty_or_an_endless_sound_is_refused() {
        for sound in [Vec::new(), vec![0; MAX_SOUND_BYTES as usize + 1]] {
            let files = FakeFiles::default();
            assert!(update(&StubInternet::answering(sound), &files).fetch(alarm()).is_err());
            assert_eq!(files.file(UPDATE_SOUND), None);
        }
    }
}
