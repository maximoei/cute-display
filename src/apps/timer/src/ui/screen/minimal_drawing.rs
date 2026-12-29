use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;
use ui::clock_face::{LINE, TIME};
use ui::mark::Mark;
use ui::minimal_page::{draw_dots, write_name};

use super::ui_state::{Count, TimerPage};

const UNIT_GAP: i32 = 8;

/// The count, under the chosen mode, or under what is counted down.
pub fn draw<D: DrawTarget<Color = BinaryColor>>(page: &TimerPage, target: &mut D, area: Rectangle) {
    if let Some(status) = &page.short_status {
        write_name(target, status, area);
    } else if let Some((chosen, mode)) = page.modes.iter().enumerate().find(|(_, tab)| tab.mark == Mark::Chosen) {
        write_name(target, mode.name, area);
        draw_dots(target, chosen, page.modes.len(), area);
    }
    draw_count(target, page.count, area.center());
}

fn draw_count<D: DrawTarget<Color = BinaryColor>>(target: &mut D, count: Count, centre: Point) {
    let number = count.number().to_string();
    let (number_width, unit_width) = (TIME.width(&number) as i32, LINE.width(count.unit()) as i32);
    let left = centre.x - (number_width + UNIT_GAP + unit_width) / 2;
    TIME.draw_centred(target, &number, Point::new(left + number_width / 2, centre.y));
    let unit_below_centre = (TIME.height as i32 - LINE.height as i32) / 2;
    LINE.draw_centred(target, count.unit(), Point::new(left + number_width + UNIT_GAP + unit_width / 2, centre.y + unit_below_centre));
}

#[cfg(test)]
mod tests {
    use hal::display::{Frame, HEIGHT, WIDTH};
    use ui_testing::references;

    use super::*;
    use crate::ui::screen::ui_state::ModeTab;

    const AREA: Rectangle = Rectangle::new(Point::new(8, 8), Size::new(382, 224));

    fn set_page() -> TimerPage {
        let modes = ["Timer", "Pomodoro", "Nap"].map(|name| ModeTab { name, mark: if name == "Pomodoro" { Mark::Chosen } else { Mark::Plain } });
        TimerPage { modes, count: Count::Minutes(25), status: "Work, then 5 min of rest; 4 rounds".into(), short_status: None, hint: "" }
    }

    fn started_page(count: Count, status: &str) -> TimerPage {
        TimerPage { count, status: status.into(), short_status: Some(status.into()), ..set_page() }
    }

    fn render(state: &TimerPage) -> Frame {
        let mut frame = Frame::blank();
        draw(state, &mut frame, AREA);
        frame
    }

    #[test]
    fn nothing_is_drawn_outside_the_area() {
        for state in [set_page(), started_page(Count::Minutes(120), "Tijd om wakker te worden"), started_page(Count::Seconds(0), "Time is up")] {
            let frame = render(&state);
            for point in Rectangle::new(Point::zero(), Size::new(WIDTH.into(), HEIGHT.into())).points() {
                assert!(!frame.is_ink(point.x, point.y) || AREA.contains(point), "{state:?}: ink at {point}");
            }
        }
    }

    #[test]
    fn the_page_set_looks_as_its_reference() {
        references::check(&render(&set_page()), env!("CARGO_MANIFEST_DIR"), "set-minimal");
    }

    #[test]
    fn a_round_looks_as_its_reference() {
        references::check(&render(&started_page(Count::Minutes(17), "Work, round 2 of 4")), env!("CARGO_MANIFEST_DIR"), "round-minimal");
    }

    #[test]
    fn the_last_minute_looks_as_its_reference() {
        references::check(&render(&started_page(Count::Seconds(42), "Counting down")), env!("CARGO_MANIFEST_DIR"), "last-minute-minimal");
    }
}
