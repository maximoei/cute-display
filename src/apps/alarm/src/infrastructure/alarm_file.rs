use conf_text::ConfText;
use domain::calendar::Weekday;
use domain::files::Files;
use domain::time::TimeOfDay;

use crate::domain::alarm_clock::{AlarmSchedule, AlarmSettings, AlarmSettingsStore, Ringtone};
use crate::domain::wake_up_light::WakeUpLight;

pub const ALARM_FILE: &str = "alarm.conf";

const ENABLED: &str = "enabled";
const OFF: &str = "off";
const RINGTONE: &str = "ringtone";
const CHIME: &str = "chime";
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

fn key(day: Weekday) -> &'static str {
    match day {
        Weekday::Monday => "monday",
        Weekday::Tuesday => "tuesday",
        Weekday::Wednesday => "wednesday",
        Weekday::Thursday => "thursday",
        Weekday::Friday => "friday",
        Weekday::Saturday => "saturday",
        Weekday::Sunday => "sunday",
    }
}

fn encode(settings: &AlarmSettings) -> String {
    let schedule = &settings.schedule;
    let times: Vec<(&str, String)> = Weekday::ALL
        .iter()
        .map(|&day| {
            let time = schedule.time_on(day).map_or_else(|| OFF.into(), |t| format!("{:02}:{:02}", t.hour(), t.minute()));
            (key(day), time)
        })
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
    let light = settings.wake_up_light;
    let (minutes, brightness) = (light.minutes().to_string(), format!("{}%", light.brightness_percent()));
    pairs.extend([(LIGHT_MINUTES, minutes.as_str()), (LIGHT_BRIGHTNESS, brightness.as_str())]);
    ConfText::render(&pairs)
}

fn decode(conf: &ConfText) -> AlarmSettings {
    let mut schedule = AlarmSchedule::default();
    schedule.enabled = conf.get(ENABLED) == Some("yes");
    for day in Weekday::ALL {
        schedule.set_time_on(day, conf.get(key(day)).and_then(time_of_day));
    }
    let ringtone = match conf.get(RINGTONE) {
        None | Some(CHIME) => Ringtone::Chime,
        Some(name) => Ringtone::Recorded(name.into()),
    };
    AlarmSettings { schedule, ringtone, wake_up_light: wake_up_light(conf) }
}

fn wake_up_light(conf: &ConfText) -> WakeUpLight {
    let light = WakeUpLight::default();
    let light = conf.get(LIGHT_MINUTES).and_then(|text| light.with_minutes(text.parse().ok()?)).unwrap_or(light);
    let brightness = conf.get(LIGHT_BRIGHTNESS).and_then(|text| text.trim_end_matches('%').trim_end().parse().ok());
    brightness.and_then(|percent| light.with_brightness_percent(percent)).unwrap_or(light)
}

fn time_of_day(text: &str) -> Option<TimeOfDay> {
    let (hour, minute) = text.split_once(':')?;
    TimeOfDay::new(hour.trim().parse().ok()?, minute.trim().parse().ok()?)
}

#[cfg(test)]
mod tests {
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
        AlarmSettings { schedule, ringtone: Ringtone::Recorded("Lost Ark.mp3".into()), wake_up_light }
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
             saturday = 09:05\nsunday = off\nringtone = Lost Ark.mp3\nlight_minutes = 20\nlight_brightness = 60%\n"
        );
        assert!(encode(&AlarmSettings::default()).ends_with("ringtone = chime\nlight_minutes = 30\nlight_brightness = 100%\n"));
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
