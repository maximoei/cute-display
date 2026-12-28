use hal::light::{Brightness, DimmableLight};

use crate::bench::{eventually, let_the_speaker_settle, Image, Setup, ALARM_CONF, GENERAL_CONF, HOME_ASSISTANT_CONF, MINUTE, MORNING_UPDATE_CONF};

/// Weather in the foreground, an alarm at seven on Saturday morning, the RTC at six.
fn waking_at_seven() -> Image {
    let setup = Setup::default()
        .with_file(GENERAL_CONF, "time_zone = UTC0\napps = weather, alarm\n")
        .with_file(ALARM_CONF, "enabled = yes\nsaturday = 07:00\n");
    Image::start(setup)
}

#[test]
fn half_an_hour_before_the_alarm_the_lights_come_up_like_a_sunrise() {
    let image = waking_at_seven();
    image.advance(25 * MINUTE);
    assert_eq!(image.reading_lamp.brightness(), Brightness::OFF, "still night at 06:25");
    image.advance(20 * MINUTE);
    let at_quarter_to = image.reading_lamp.brightness();
    assert!(at_quarter_to > Brightness::OFF, "dawn at 06:45");
    image.advance(10 * MINUTE);
    assert!(image.reading_lamp.brightness() > at_quarter_to, "brighter at 06:55");
}

#[test]
fn the_wake_up_light_rises_over_the_minutes_and_to_the_brightness_on_the_card() {
    let setup = Setup::default()
        .with_file(GENERAL_CONF, "time_zone = UTC0\napps = weather, alarm\n")
        .with_file(ALARM_CONF, "enabled = yes\nsaturday = 07:00\nlight_minutes = 10\nlight_brightness = 40%\n");
    let image = Image::start(setup);
    image.advance(49 * MINUTE);
    assert_eq!(image.reading_lamp.brightness(), Brightness::OFF, "still night at 06:49");
    image.advance(6 * MINUTE);
    assert_eq!(image.reading_lamp.brightness(), Brightness::percent(10), "half way at 06:55");
    image.advance(5 * MINUTE);
    assert_eq!(image.reading_lamp.brightness(), Brightness::percent(40), "ringing at 07:00");
}

#[test]
fn at_its_time_the_alarm_comes_to_the_front_and_rings_and_the_long_button_snoozes_it_nine_minutes() {
    let image = waking_at_seven();
    assert_eq!(image.screen_line("front").as_deref(), Some("front weather"));
    image.advance(60 * MINUTE);
    assert_eq!(image.screen_line("front").as_deref(), Some("front alarm"));
    assert_eq!(image.screen_line("alarm").as_deref(), Some("alarm Good morning!"));
    assert!(eventually(|| image.speaker.sounds_heard() > 0), "it rings");

    image.press_long_button();
    assert_eq!(image.screen_line("alarm").as_deref(), Some("alarm Snoozing until 07:09"));
    let_the_speaker_settle();
    let rung = image.speaker.sounds_started();
    image.advance(8 * MINUTE);
    let_the_speaker_settle();
    assert_eq!(image.speaker.sounds_started(), rung, "silent while it snoozes");
    image.advance(2 * MINUTE);
    assert_eq!(image.screen_line("alarm").as_deref(), Some("alarm Good morning!"));
    assert!(eventually(|| image.speaker.sounds_started() > rung), "it rings again at 07:09");
}

#[test]
fn left_alone_the_alarm_rings_fifteen_minutes_then_stops() {
    let image = waking_at_seven();
    image.advance(60 * MINUTE + 14 * MINUTE);
    assert_eq!(image.screen_line("alarm").as_deref(), Some("alarm Good morning!"), "still ringing at 07:14");
    image.advance(MINUTE);
    assert_eq!(image.screen_line("alarm").as_deref(), Some("alarm Alarm Saturday at 07:00"), "next week's at 07:15");
    let_the_speaker_settle();
    let stopped = image.speaker.sounds_started();
    image.advance(10 * MINUTE);
    let_the_speaker_settle();
    assert_eq!(image.speaker.sounds_started(), stopped, "silent once stopped");
}

#[test]
fn holding_the_yellow_and_the_long_buttons_together_stops_the_alarm_and_its_light() {
    let image = waking_at_seven();
    image.advance(60 * MINUTE);
    assert!(image.reading_lamp.brightness() > Brightness::OFF);
    image.hold_yellow_and_long_buttons();
    assert_eq!(image.screen_line("alarm").as_deref(), Some("alarm Alarm Saturday at 07:00"));
    assert_eq!(image.reading_lamp.brightness(), Brightness::OFF);
}

#[test]
fn a_wake_up_time_set_with_the_controls_is_kept_on_the_card_and_rings() {
    let image = Image::start(Setup::default());
    assert_eq!(image.screen_line("alarm").as_deref(), Some("alarm Alarm off"));
    let saturday = |image: &Image| image.screen_lines("row").into_iter().find(|row| row.starts_with("row Saturday"));

    image.press_long_button();
    assert_eq!(saturday(&image).as_deref(), Some("row Saturday off *"), "the settings open on today");
    image.press_long_button();
    assert_eq!(saturday(&image).as_deref(), Some("row Saturday [07]:00 *"), "its hour, first at seven");
    image.press_long_button();
    assert_eq!(saturday(&image).as_deref(), Some("row Saturday 07:[00] *"), "then its minutes");
    image.press_long_button();
    assert_eq!(saturday(&image).as_deref(), Some("row Saturday 07:00 *"), "set");
    image.press_yellow_button();
    assert_eq!(image.screen_line("alarm").as_deref(), Some("alarm Alarm off"), "back on the clock");
    image.press_yellow_button();
    assert_eq!(image.screen_line("alarm").as_deref(), Some("alarm Alarm today at 07:00"), "switched on");

    let conf = image.file(ALARM_CONF).unwrap_or_default();
    assert!(conf.contains("enabled = yes") && conf.contains("saturday = 07:00"), "{conf}");
    image.advance(60 * MINUTE);
    assert_eq!(image.screen_line("alarm").as_deref(), Some("alarm Good morning!"));
    assert!(eventually(|| image.speaker.sounds_heard() > 0), "it rings");
}

#[test]
fn a_volume_set_with_the_controls_is_heard_and_kept_on_the_card() {
    let setup = Setup::default()
        .with_file(GENERAL_CONF, "time_zone = UTC0\napps = alarm\n")
        .with_file(ALARM_CONF, "enabled = yes\nsaturday = 07:00\nvolume = 60%\n");
    let image = Image::start(setup);
    let volume = || image.screen_lines("row").into_iter().find(|row| row.starts_with("row Alarm volume"));

    image.press_long_button();
    image.turn_wheel(3);
    assert_eq!(volume().as_deref(), Some("row Alarm volume 60% *"));
    image.press_long_button();
    assert!(eventually(|| image.speaker.sounds_heard() > 0), "the ringtone plays");
    image.turn_wheel(-3);
    assert_eq!(volume().as_deref(), Some("row Alarm volume [45%] *"));
    image.press_long_button();
    let conf = image.file(ALARM_CONF).unwrap_or_default();
    assert!(conf.contains("volume = 45%") && conf.contains("saturday = 07:00"), "{conf}");
}

#[test]
fn a_spoken_update_is_asked_for_before_the_alarm_and_plays_once_when_the_alarm_is_stopped() {
    const REPORT: &str = "https://home/alarm?next=";
    const SOUND: &str = "https://home/sounds/";
    let speech = include_bytes!("../../../../libs/sound_files/testdata/a1000-mono-22050.mp3").as_slice();
    let setup = Setup::default()
        .with_file(GENERAL_CONF, "time_zone = UTC0\napps = alarm\n")
        .with_file(ALARM_CONF, "enabled = yes\nsaturday = 07:00\n")
        .with_file(MORNING_UPDATE_CONF, "next_alarm_url = https://home/alarm?next={next_alarm}\nsound_url = https://home/sounds/{date}.mp3\n")
        .with_wifi();
    let image = Image::start(Setup { http: setup.http.clone().answering(REPORT, "").answering(SOUND, speech), ..setup });
    let asked = |start: &str| image.http.asked().into_iter().filter(|url| url.starts_with(start)).collect::<Vec<_>>();

    image.advance(MINUTE);
    assert!(eventually(|| asked(REPORT) == ["https://home/alarm?next=2026-09-26T07:00:00"]), "{:?}", asked(REPORT));
    image.advance(55 * MINUTE);
    assert!(asked(SOUND).is_empty(), "too early at 06:56");
    image.advance(3 * MINUTE);
    assert!(eventually(|| asked(SOUND) == ["https://home/sounds/2026-09-26.mp3"]), "{:?}", asked(SOUND));

    image.advance(MINUTE);
    assert_eq!(image.screen_line("alarm").as_deref(), Some("alarm Good morning!"));
    assert!(eventually(|| image.speaker.sounds_heard() > 0), "it rings");
    let_the_speaker_settle();
    let rung = image.speaker.sounds_started();
    image.hold_yellow_and_long_buttons();
    assert!(eventually(|| image.speaker.sounds_started() > rung), "the update follows the alarm");
}

#[test]
fn an_alarm_changed_in_home_assistant_is_taken_over_saved_and_confirmed() {
    const HOME: &str = "https://home/hook";
    let setup = Setup::default()
        .with_file(GENERAL_CONF, "time_zone = UTC0\napps = alarm\n")
        .with_file(ALARM_CONF, "enabled = yes\nsaturday = 07:00\nsunday = 09:00\n")
        .with_file(HOME_ASSISTANT_CONF, "url = https://home/hook\n")
        .with_wifi();
    let image = Image::start(Setup { http: setup.http.clone().answering(HOME, "change = a1\nsaturday = 08:30\n"), ..setup });

    image.advance(MINUTE);
    assert!(eventually(|| image.http.asked().iter().any(|url| url.contains("saturday=08:30") && url.ends_with("&applied=a1"))), "{:?}", image.http.asked());
    assert_eq!(image.screen_line("alarm").as_deref(), Some("alarm Alarm today at 08:30"));
    let conf = image.file(ALARM_CONF).unwrap_or_default();
    assert!(conf.contains("saturday = 08:30") && conf.contains("sunday = 09:00"), "{conf}");
}
