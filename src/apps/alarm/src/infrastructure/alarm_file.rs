use conf_text::ConfText;
use domain::calendar::Weekday;
use domain::files::Files;
use domain::sound::Volume;

use crate::domain::alarm_clock::{AlarmSchedule, AlarmSettings, AlarmSettingsStore, Ringtone};
use crate::domain::wake_up_light::WakeUpLight;
use crate::infrastructure::alarm_text::{day_key, day_time, parse_time, ENABLED};

pub const ALARM_FILE: &str = "alarm.conf";

const RINGTONE: &str = "ringtone";
const CHIME: &str = "chime";
const VOLUME: &str = "volume";
const UPDATE_VOLUME: &str = "update_volume";
const LIGHT_MINUTES: &str = "light_minutes";
const LIGHT_BRIGHTNESS: &str = "light_brightness";

pub struct AlarmFile {
    files: Box<dyn Files>,
}

impl AlarmFile {
    pub fn new(files: Box<dyn Files>) -> Self {
        Self { files }
    }
}

impl AlarmSettingsStore for AlarmFile {
    fn load(&mut self) -> Option<AlarmSettings> {
        match self.files.read(ALARM_FILE) {
            Ok(text) => text.map(|text| decode(&ConfText::parse(&text))),
            Err(unavailable) => {
                log::warn!("alarm: {unavailable}; no alarm until it is set again");
                None
            }
        }
    }

    fn save(&mut self, settings: &AlarmSettings) {
        if let Err(unavailable) = self.files.write(ALARM_FILE, &encode(settings)) {
            log::warn!("alarm: {unavailable}; the change holds until the power goes");
        }
    }
}

fn encode(settings: &AlarmSettings) -> String {
    let schedule = &settings.schedule;
    let times: Vec<(&str, String)> = Weekday::ALL
        .iter()
        .map(|&day| (day_key(day), day_time(schedule, day)))
        .collect();
    let mut pairs = vec![(ENABLED, if schedule.enabled { "yes" } else { "no" })];
    pairs.extend(times.iter().map(|(day, time)| (*day, time.as_str())));
    pairs.push((
        RINGTONE,
        match &settings.ringtone {
            Ringtone::Chime => CHIME,
            Ringtone::Recorded(name) => name,
        },
    ));
    let volume = percent_text(settings.volume.as_percent());
    let update_volume = settings.update_volume.map(|volume| percent_text(volume.as_percent()));
    pairs.push((VOLUME, volume.as_str()));
    pairs.extend(update_volume.iter().map(|volume| (UPDATE_VOLUME, volume.as_str())));
    let light = settings.wake_up_light;
    let (minutes, brightness) = (light.minutes().to_string(), percent_text(light.brightness_percent()));
    pairs.extend([(LIGHT_MINUTES, minutes.as_str()), (LIGHT_BRIGHTNESS, brightness.as_str())]);
    ConfText::render(&pairs)
}

fn decode(conf: &ConfText) -> AlarmSettings {
    let mut schedule = AlarmSchedule::default();
    schedule.enabled = conf.get(ENABLED) == Some("yes");
    for day in Weekday::ALL {
        schedule.set_time_on(day, conf.get(day_key(day)).and_then(parse_time));
    }
    let ringtone = match conf.get(RINGTONE) {
        None | Some(CHIME) => Ringtone::Chime,
        Some(name) => Ringtone::Recorded(name.into()),
    };
    AlarmSettings {
        schedule,
        ringtone,
        volume: volume(conf, VOLUME).unwrap_or(AlarmSettings::default().volume),
        update_volume: volume(conf, UPDATE_VOLUME),
        wake_up_light: wake_up_light(conf),
    }
}

/// `None` for 0: an alarm that nobody hears is not one.
fn volume(conf: &ConfText, key: &str) -> Option<Volume> {
    percent(conf, key).filter(|percent| (1..=100).contains(percent)).map(Volume::percent)
}

fn percent_text(percent: u8) -> String {
    format!("{percent}%")
}

fn percent(conf: &ConfText, key: &str) -> Option<u8> {
    conf.get(key)?.trim_end_matches('%').trim_end().parse().ok()
}

fn wake_up_light(conf: &ConfText) -> WakeUpLight {
    let light = WakeUpLight::default();
    let light = conf.get(LIGHT_MINUTES).and_then(|text| light.with_minutes(text.parse().ok()?)).unwrap_or(light);
    percent(conf, LIGHT_BRIGHTNESS).and_then(|percent| light.with_brightness_percent(percent)).unwrap_or(light)
}

#[cfg(test)]
mod tests {
    use domain::time::TimeOfDay;
    use domain_testing::files::FakeFiles;

    use super::*;

    fn weekdays_at_seven() -> AlarmSettings {
        let mut schedule = AlarmSchedule::default();
        schedule.enabled = true;
        for day in [Weekday::Monday, Weekday::Tuesday, Weekday::Wednesday, Weekday::Thursday, Weekday::Friday] {
            schedule.set_time_on(day, TimeOfDay::new(7, 0));
        }
        schedule.set_time_on(Weekday::Saturday, TimeOfDay::new(9, 5));
        let wake_up_light = WakeUpLight::default().with_minutes(20).unwrap().with_brightness_percent(60).unwrap();
        AlarmSettings {
            schedule,
            ringtone: Ringtone::Recorded("Lost Ark.mp3".into()),
            volume: Volume::percent(80),
            update_volume: Some(Volume::percent(45)),
            wake_up_light,
        }
    }

    #[test]
    fn settings_come_back_as_they_were_saved() {
        let files = FakeFiles::default();
        let mut file = AlarmFile::new(Box::new(files.clone()));
        file.save(&weekdays_at_seven());
        assert_eq!(file.load(), Some(weekdays_at_seven()));
        assert!(files.read(ALARM_FILE).unwrap().is_some());
    }

    #[test]
    fn the_file_is_readable_by_a_person() {
        assert_eq!(
            encode(&weekdays_at_seven()),
            "enabled = yes\nmonday = 07:00\ntuesday = 07:00\nwednesday = 07:00\nthursday = 07:00\nfriday = 07:00\n\
             saturday = 09:05\nsunday = off\nringtone = Lost Ark.mp3\nvolume = 80%\nupdate_volume = 45%\nlight_minutes = 20\nlight_brightness = 60%\n"
        );
        assert!(encode(&AlarmSettings::default()).ends_with("ringtone = chime\nvolume = 100%\nlight_minutes = 30\nlight_brightness = 100%\n"));
    }

    #[test]
    fn a_damaged_line_loses_only_its_own_day() {
        let files = FakeFiles::default();
        files.write(ALARM_FILE, "enabled = yes\nmonday = 25:00\ntuesday = 6:30\nwednesday = soon\n").unwrap();
        let settings = AlarmFile::new(Box::new(files)).load().unwrap();
        assert!(settings.schedule.enabled);
        assert_eq!(settings.schedule.time_on(Weekday::Monday), None);
        assert_eq!(settings.schedule.time_on(Weekday::Tuesday), TimeOfDay::new(6, 30));
        assert_eq!(settings.schedule.time_on(Weekday::Wednesday), None);
        assert_eq!(settings.ringtone, Ringtone::Chime, "no ringtone line is the chime");
        assert_eq!(settings.wake_up_light, WakeUpLight::default(), "nor any line of the light");
        assert_eq!((settings.volume, settings.update_volume), (Volume::percent(100), None), "nor of the volumes");
    }

    #[test]
    fn a_volume_that_is_silent_or_damaged_is_as_if_not_set() {
        for text in ["volume = 0%\nupdate_volume = 0\n", "volume = 101%\nupdate_volume = loud\n"] {
            let files = FakeFiles::with(ALARM_FILE, text);
            let settings = AlarmFile::new(Box::new(files)).load().unwrap();
            assert_eq!((settings.volume, settings.update_volume), (Volume::percent(100), None));
        }
    }

    #[test]
    fn a_damaged_line_of_the_light_loses_only_itself() {
        let files = FakeFiles::default();
        for (text, light) in [
            ("light_minutes = 90\nlight_brightness = 40%\n", WakeUpLight::default().with_brightness_percent(40)),
            ("light_minutes = 0\nlight_brightness = bright\n", WakeUpLight::default().with_minutes(0)),
        ] {
            files.write(ALARM_FILE, text).unwrap();
            assert_eq!(AlarmFile::new(Box::new(files.clone())).load().map(|settings| settings.wake_up_light), light);
        }
    }

    #[test]
    fn no_file_is_no_settings() {
        assert_eq!(AlarmFile::new(Box::new(FakeFiles::default())).load(), None);
    }
}
