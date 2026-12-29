use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;
use forecast::icons;
use forecast::units::temperature;
use ui::clock_face::{LINE, TIME};
use ui::minimal_page::{write_line_below, write_name};

use super::ui_state::{ShownPage, TodayPage, WeatherUiState, WeekDay};
use super::NO_FORECAST;

const DAY_ICON: u32 = 40;
const NAME_ABOVE_CENTRE: i32 = 70;
const ICON_ABOVE_CENTRE: i32 = 18;
const HIGH_BELOW_CENTRE: i32 = 36;
const LOW_BELOW_CENTRE: i32 = 70;

/// The temperature now, or a column for each of the days after today.
pub fn draw<D: DrawTarget<Color = BinaryColor>>(state: &WeatherUiState, target: &mut D, area: Rectangle) {
    match &state.page {
        ShownPage::Today(Some(today)) => draw_today(target, today, state, area),
        ShownPage::Week(Some(days)) => draw_coming_days(target, days.get(1..).unwrap_or_default(), area),
        ShownPage::Today(None) | ShownPage::Week(None) => {
            LINE.draw_centred(target, NO_FORECAST.to(state.language), area.center());
            if let Some(trouble) = &state.trouble {
                write_line_below(target, trouble, area);
            }
        }
    }
}

fn draw_today<D: DrawTarget<Color = BinaryColor>>(target: &mut D, today: &TodayPage, state: &WeatherUiState, area: Rectangle) {
    write_name(target, today.sky.name(state.language), area);
    TIME.draw_centred(target, &temperature(today.temperature), area.center());
    if let Some(line) = state.trouble.as_ref().or(today.day.as_ref()) {
        write_line_below(target, line, area);
    }
}

fn draw_coming_days<D: DrawTarget<Color = BinaryColor>>(target: &mut D, days: &[WeekDay], area: Rectangle) {
    let pitch = area.size.width as i32 / days.len().max(1) as i32;
    let first = area.center().x - (days.len() as i32 - 1) * pitch / 2;
    for (n, day) in (0..).zip(days) {
        let centre = Point::new(first + n * pitch, area.center().y);
        LINE.draw_centred(target, day.name, centre - Point::new(0, NAME_ABOVE_CENTRE));
        let icon = Rectangle::with_center(centre - Point::new(0, ICON_ABOVE_CENTRE), Size::new(DAY_ICON, DAY_ICON));
        icons::draw(target, day.sky, icon.top_left, DAY_ICON);
        LINE.draw_centred(target, &day.high, centre + Point::new(0, HIGH_BELOW_CENTRE));
        LINE.draw_centred(target, &day.low, centre + Point::new(0, LOW_BELOW_CENTRE));
    }
}

#[cfg(test)]
mod tests {
    use domain::language::Language;
    use forecast::{Degrees, Sky};
    use hal::display::{Frame, HEIGHT, WIDTH};
    use ui_testing::references;

    use super::*;

    const AREA: Rectangle = Rectangle::new(Point::new(8, 8), Size::new(382, 224));

    fn state(page: ShownPage, trouble: Option<&str>) -> WeatherUiState {
        WeatherUiState { language: Language::English, title: "Paris".into(), page, status: String::new(), trouble: trouble.map(str::to_owned) }
    }

    fn today() -> ShownPage {
        ShownPage::Today(Some(Box::new(TodayPage {
            sky: Sky::PartlyCloudy,
            temperature: Degrees(-12),
            feels_like: Degrees(-18),
            day: Some("-12° / 21°   rain 45%".into()),
            humidity: "100%".into(),
            pressure: "1016 hPa".into(),
            wind: "112 km/h".into(),
            wind_from: None,
            sun: "07:40-19:43".into(),
            hours: vec![],
        })))
    }

    fn week() -> ShownPage {
        let days = [
            ("Today", Sky::Clear),
            ("Wed", Sky::Rain),
            ("Thu", Sky::Cloudy),
            ("Fri", Sky::PartlyCloudy),
            ("Sat", Sky::Fog),
            ("Sun", Sky::Snow),
            ("Mon", Sky::Storm),
        ];
        let day = |(name, sky)| WeekDay { name, sky, range: "-12° / 21°".into(), low: "-12°".into(), high: "21°".into(), rain: None };
        ShownPage::Week(Some(days.map(day).into()))
    }

    fn render(state: &WeatherUiState) -> Frame {
        let mut frame = Frame::blank();
        draw(state, &mut frame, AREA);
        frame
    }

    #[test]
    fn nothing_is_drawn_outside_the_area() {
        let trouble = Some("offline: no Wi-Fi: put wifi.conf");
        for state in [state(today(), None), state(today(), trouble), state(week(), None), state(ShownPage::Today(None), trouble), state(ShownPage::Week(Some(vec![])), None)] {
            let frame = render(&state);
            for point in Rectangle::new(Point::zero(), Size::new(WIDTH.into(), HEIGHT.into())).points() {
                assert!(!frame.is_ink(point.x, point.y) || AREA.contains(point), "{state:?}: ink at {point}");
            }
        }
    }

    #[test]
    fn today_looks_as_its_reference() {
        references::check(&render(&state(today(), None)), env!("CARGO_MANIFEST_DIR"), "today-minimal");
    }

    #[test]
    fn the_coming_days_look_as_their_reference() {
        references::check(&render(&state(week(), None)), env!("CARGO_MANIFEST_DIR"), "week-minimal");
    }

    #[test]
    fn a_failed_update_is_said_under_the_temperature_it_leaves() {
        references::check(&render(&state(today(), Some("offline: no Wi-Fi: put wifi.conf"))), env!("CARGO_MANIFEST_DIR"), "today-offline-minimal");
    }
}
