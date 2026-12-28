use conf_text::ConfText;
use domain::calendar::Weekday;
use domain::fetch::Unavailable;
use domain::files::Files;
use domain::internet::Internet;
use domain::time::TimeOfDay;

use crate::domain::home_link::{AlarmChange, AlarmReport, ChangeId, Home};
use crate::infrastructure::alarm_text::{day_key, day_time, iso, parse_time, ENABLED, OFF};

pub const HOME_CONF: &str = "home-assistant.conf";

const NO_ALARM: &str = "none";

/// Exchanges the alarms in one request: they are in the address asked for, and the answer
/// is a text like `alarm.conf` with only the changes, and their id. An answer without an id
/// holds no change.
pub struct HomeWebhook {
    url: String,
    internet: Box<dyn Internet>,
}

impl HomeWebhook {
    /// `None` unless the card says where the server is.
    pub fn from_conf(files: &dyn Files, internet: Box<dyn Internet>) -> Option<Self> {
        match files.read(HOME_CONF) {
            Ok(text) => {
                let url = ConfText::parse(&text?).get("url").filter(|url| !url.is_empty())?.to_owned();
                Some(Self { url, internet })
            }
            Err(unavailable) => {
                log::warn!("home: {unavailable}");
                None
            }
        }
    }

    fn address(&self, report: &AlarmReport) -> String {
        let schedule = &report.schedule;
        let mut query = vec![format!("{ENABLED}={}", if schedule.enabled { "yes" } else { "no" })];
        query.extend(Weekday::ALL.iter().map(|&day| format!("{}={}", day_key(day), day_time(schedule, day))));
        query.push(format!("next_alarm={}", report.next_alarm.map_or_else(|| NO_ALARM.into(), iso)));
        if let Some(ChangeId(id)) = &report.applied {
            query.push(format!("applied={id}"));
        }
        let separator = if self.url.contains('?') { '&' } else { '?' };
        format!("{}{separator}{}", self.url, query.join("&"))
    }
}

impl Home for HomeWebhook {
    fn exchange(&mut self, report: &AlarmReport) -> Result<Option<AlarmChange>, Unavailable> {
        let answer = self.internet.get(&self.address(report))?;
        Ok(change(&ConfText::parse(&String::from_utf8_lossy(&answer))))
    }
}

/// Leaves out what it does not understand: an unreadable time must not switch a day off.
fn change(conf: &ConfText) -> Option<AlarmChange> {
    let id = conf.get("change").filter(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_alphanumeric()))?;
    let enabled = match conf.get(ENABLED) {
        Some("yes") => Some(true),
        Some("no") => Some(false),
        _ => None,
    };
    let times = Weekday::ALL.iter().filter_map(|&day| Some((day, time_or_off(conf.get(day_key(day))?)?))).collect();
    Some(AlarmChange { id: ChangeId(id.into()), enabled, times })
}

fn time_or_off(text: &str) -> Option<Option<TimeOfDay>> {
    if text == OFF { Some(None) } else { parse_time(text).map(Some) }
}

#[cfg(test)]
mod tests {
    use domain::calendar::Date;
    use domain::time::LocalTime;
    use domain_testing::files::FakeFiles;
    use domain_testing::internet::StubInternet;

    use super::*;
    use crate::domain::alarm_clock::AlarmSchedule;

    fn webhook(url: &str, internet: &StubInternet) -> HomeWebhook {
        let files = FakeFiles::with(HOME_CONF, format!("url = {url}\n"));
        HomeWebhook::from_conf(&files, Box::new(internet.clone())).unwrap()
    }

    fn report() -> AlarmReport {
        let mut schedule = AlarmSchedule::default();
        schedule.enabled = true;
        schedule.set_time_on(Weekday::Monday, TimeOfDay::new(7, 5));
        let next = LocalTime { date: Date::new(2027, 1, 4).unwrap(), time_of_day: TimeOfDay::new(7, 5).unwrap(), second: 0 };
        AlarmReport { schedule, next_alarm: Some(next), applied: None }
    }

    #[test]
    fn without_an_address_there_is_no_home() {
        for files in [FakeFiles::default(), FakeFiles::with(HOME_CONF, "url =\n")] {
            assert!(HomeWebhook::from_conf(&files, Box::new(StubInternet::answering(""))).is_none());
        }
    }

    #[test]
    fn the_alarms_are_in_the_address_asked_for() {
        let internet = StubInternet::answering("");
        assert_eq!(webhook("https://home/x", &internet).exchange(&report()), Ok(None));
        let applied = AlarmReport { schedule: AlarmSchedule::default(), next_alarm: None, applied: Some(ChangeId("a1".into())) };
        webhook("https://home/x?y=1", &internet).exchange(&applied).unwrap();
        assert_eq!(internet.asked(), [
            "https://home/x?enabled=yes&monday=07:05&tuesday=off&wednesday=off&thursday=off&friday=off&saturday=off&sunday=off&next_alarm=2027-01-04T07:05:00",
            "https://home/x?y=1&enabled=no&monday=off&tuesday=off&wednesday=off&thursday=off&friday=off&saturday=off&sunday=off&next_alarm=none&applied=a1",
        ]);
    }

    #[test]
    fn the_answer_holds_the_changes_only() {
        let internet = StubInternet::answering("change = a1\nenabled = no\ntuesday = 06:30\nsunday = off\n");
        let change = webhook("https://home/x", &internet).exchange(&report()).unwrap().unwrap();
        let times = vec![(Weekday::Tuesday, TimeOfDay::new(6, 30)), (Weekday::Sunday, None)];
        assert_eq!(change, AlarmChange { id: ChangeId("a1".into()), enabled: Some(false), times });
    }

    #[test]
    fn what_it_does_not_understand_changes_nothing() {
        let answered = |body: &str| webhook("https://home/x", &StubInternet::answering(body)).exchange(&report()).unwrap();
        assert_eq!(answered("<html lang=\"en\">\nmonday = off\n"), None, "no id");
        assert_eq!(answered("change = a&b\nmonday = off\n"), None, "an id that does not fit in an address");
        let change = answered("change = a1\nenabled = maybe\nmonday = 25:00\ntuesday =\n").unwrap();
        assert_eq!((change.enabled, change.times), (None, vec![]));
    }

    #[test]
    fn without_an_answer_it_says_so() {
        assert!(webhook("https://home/x", &StubInternet::unavailable("offline")).exchange(&report()).is_err());
    }
}
