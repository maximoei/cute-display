//! How the alarms are written, on the card and to a server.

use domain::calendar::Weekday;
use domain::time::{LocalTime, TimeOfDay};

use crate::domain::alarm_clock::AlarmSchedule;

pub const ENABLED: &str = "enabled";
pub const OFF: &str = "off";

pub fn day_key(day: Weekday) -> &'static str {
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

pub fn day_time(schedule: &AlarmSchedule, day: Weekday) -> String {
    schedule.time_on(day).map_or_else(|| OFF.into(), |time| format!("{:02}:{:02}", time.hour(), time.minute()))
}

pub fn parse_time(text: &str) -> Option<TimeOfDay> {
    let (hour, minute) = text.split_once(':')?;
    TimeOfDay::new(hour.trim().parse().ok()?, minute.trim().parse().ok()?)
}

pub fn iso_date(time: LocalTime) -> String {
    format!("{:04}-{:02}-{:02}", time.date.year(), time.date.month(), time.date.day())
}

pub fn iso(time: LocalTime) -> String {
    format!("{}T{:02}:{:02}:{:02}", iso_date(time), time.time_of_day.hour(), time.time_of_day.minute(), time.second)
}
