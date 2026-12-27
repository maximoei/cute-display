use std::time::Duration;

use hal::light::{Brightness, DimmableLight};

use crate::bench::{Image, Setup, MINUTE, SETTINGS_CONF};

#[test]
fn the_screen_stays_lit_until_a_setting_says_otherwise() {
    let image = Image::start(Setup::default());
    image.advance(MINUTE);
    assert!(image.front_light.brightness() > Brightness::OFF, "lit without a touch");
    image.advance(60 * MINUTE);
    assert!(image.front_light.brightness() > Brightness::OFF, "still lit an hour on");
}

#[test]
fn a_touch_lights_the_screen_for_the_ten_seconds_chosen() {
    let image = Image::start(Setup::default().with_file(SETTINGS_CONF, "backlight = 10s\n"));
    image.advance(MINUTE);
    assert_eq!(image.front_light.brightness(), Brightness::OFF, "dark until touched");
    image.turn_wheel(1);
    assert!(image.front_light.brightness() > Brightness::OFF, "lit by a touch");
    image.advance(Duration::from_secs(9));
    assert!(image.front_light.brightness() > Brightness::OFF, "still lit nine seconds on");
    image.advance(Duration::from_secs(2));
    assert_eq!(image.front_light.brightness(), Brightness::OFF, "dark again after ten");
}
