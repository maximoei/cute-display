//! What the pages of the minimal look have around their centre: a name above it, and a line
//! or a dot for each choice below it.

use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Circle, PrimitiveStyle, Rectangle};

use crate::clock_face::{Letters, LINE};

const NAME_ABOVE_CENTRE: i32 = 88;
const LINE_BELOW_CENTRE: i32 = 88;
const DOTS_BELOW_CENTRE: i32 = 94;
const DOT_PITCH: i32 = 18;
const CHOSEN_DOT: u32 = 9;
const PLAIN_DOT: u32 = 3;

pub fn write_name<D: DrawTarget<Color = BinaryColor>>(target: &mut D, name: &str, area: Rectangle) {
    write_capitals(target, name, area.center() - Point::new(0, NAME_ABOVE_CENTRE), area.size.width);
}

pub fn write_line_below<D: DrawTarget<Color = BinaryColor>>(target: &mut D, line: &str, area: Rectangle) {
    write_capitals(target, line, area.center() + Point::new(0, LINE_BELOW_CENTRE), area.size.width);
}

pub fn draw_dots<D: DrawTarget<Color = BinaryColor>>(target: &mut D, chosen: usize, count: usize, area: Rectangle) {
    let centre = area.center() + Point::new(0, DOTS_BELOW_CENTRE);
    let first = centre.x - (count.saturating_sub(1) as i32 * DOT_PITCH) / 2;
    for (dot, n) in (0..count).zip(0..) {
        let diameter = if dot == chosen { CHOSEN_DOT } else { PLAIN_DOT };
        let _ = Circle::with_center(Point::new(first + n * DOT_PITCH, centre.y), diameter)
            .into_styled(PrimitiveStyle::with_fill(BinaryColor::On))
            .draw(target);
    }
}

/// Small letters are narrower: a text too wide in capitals keeps them.
fn write_capitals<D: DrawTarget<Color = BinaryColor>>(target: &mut D, text: &str, centre: Point, width: u32) {
    let capitals = text.to_uppercase();
    let shown = if LINE.width(&capitals) <= width { capitals } else { beginning_that_fits(&LINE, text, width) };
    LINE.draw_centred(target, &shown, centre);
}

pub(crate) fn beginning_that_fits(letters: &Letters, text: &str, width: u32) -> String {
    let mut shown = text.to_owned();
    while letters.width(&shown) > width {
        shown.pop();
    }
    shown
}

#[cfg(test)]
mod tests {
    use hal::display::{Frame, HEIGHT, WIDTH};

    use super::*;

    const AREA: Rectangle = Rectangle::new(Point::new(8, 8), Size::new(382, 224));

    fn drawn(draw: impl Fn(&mut Frame)) -> Frame {
        let mut frame = Frame::blank();
        draw(&mut frame);
        frame
    }

    #[test]
    fn nothing_is_drawn_outside_the_area() {
        for text in ["Rain", "Work, round 2 of 4", "A sound with a name far too long for one line of the screen, even in small letters"] {
            let frame = drawn(|frame| {
                write_name(frame, text, AREA);
                write_line_below(frame, text, AREA);
                draw_dots(frame, 2, 12, AREA);
            });
            for point in Rectangle::new(Point::zero(), Size::new(WIDTH.into(), HEIGHT.into())).points() {
                assert!(!frame.is_ink(point.x, point.y) || AREA.contains(point), "{text}: ink at {point}");
            }
        }
    }

    #[test]
    fn a_name_is_in_capitals_only_when_they_fit() {
        let name = |text: &str| drawn(|frame| write_name(frame, text, AREA));
        assert!(name("Rain") == name("RAIN"));
        let long = "Every day at 22:30 for eight hours";
        assert!(LINE.width(long) <= AREA.size.width);
        assert!(name(long) != name(&long.to_uppercase()));
    }

    #[test]
    fn the_dots_say_which_one_is_chosen() {
        let dots = |chosen| drawn(|frame| draw_dots(frame, chosen, 3, AREA));
        assert!(dots(0) != dots(1) && dots(1) != dots(2));
    }
}
