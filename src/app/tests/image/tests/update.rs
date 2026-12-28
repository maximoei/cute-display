use std::time::Duration;

use app::image::NEWEST_FIRMWARE;

use crate::bench::{Image, Setup, ALARM_CONF, GENERAL_CONF, MINUTE};

const IMAGE_URL: &str = "https://example.com/2.bin";
const NETWORK_TURN: Duration = Duration::from_secs(2);

fn image_with_a_release(setup: Setup) -> Image {
    let http = setup.http.clone().answering(NEWEST_FIRMWARE, format!("version = 2\nimage = {IMAGE_URL}\nbytes = 9\n")).answering(IMAGE_URL, "the image");
    let setup = Setup { http, ..setup }.with_file(GENERAL_CONF, "time_zone = UTC0\napps = alarm\n").with_wifi();
    Image::start(setup)
}

fn press_update(image: &Image) {
    image.press_long_button();
    image.advance(NETWORK_TURN);
}

fn go_to_update(image: &Image) {
    image.click_wheel();
    image.turn_wheel(-1);
}

fn update_row(image: &Image) -> Option<String> {
    image.screen_lines("setting").pop()
}

#[test]
fn an_update_is_checked_for_then_installed_then_the_clock_restarts() {
    let image = image_with_a_release(Setup::default());
    go_to_update(&image);
    assert_eq!(update_row(&image).as_deref(), Some("setting Update check *"));
    press_update(&image);
    assert_eq!(update_row(&image).as_deref(), Some("setting Update install *"));
    assert_eq!(image.firmware.installed(), None);
    press_update(&image);
    assert_eq!(image.firmware.installed().as_deref(), Some(&b"the image"[..]));
    assert_eq!(image.firmware.restarts(), 1);
}

#[test]
fn an_update_waits_while_an_alarm_is_close() {
    // The image starts at six on a Saturday.
    let image = image_with_a_release(Setup::default().with_file(ALARM_CONF, "enabled = yes\nsaturday = 06:10\n"));
    go_to_update(&image);
    press_update(&image);
    press_update(&image);
    assert_eq!(update_row(&image).as_deref(), Some("setting Update not now *"));
    assert_eq!(image.firmware.restarts(), 0);
}

#[test]
fn a_firmware_that_ran_for_a_minute_is_kept() {
    let image = Image::start(Setup::default());
    image.advance(MINUTE - Duration::from_secs(1));
    assert!(!image.firmware.is_confirmed());
    image.advance(Duration::from_secs(2));
    assert!(image.firmware.is_confirmed());
}
