//! A page with one row of a list on it: its name, its value in large letters, and a dot for
//! each row of the list.

use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle};

use crate::clock_face::{Letters, LINE, TIME, VALUE};
use crate::minimal_page::{beginning_that_fits, draw_dots, write_name};

const UNDERLINE_GAP: i32 = 8;
const UNDERLINE_HEIGHT: u32 = 4;

pub struct OneChoice<'a> {
    pub name: &'a str,
    /// The part that the wheel changes is in brackets: `[07]:30`.
    pub value: &'a str,
    pub row: usize,
    pub rows: usize,
}

impl OneChoice<'_> {
    pub fn draw<D: DrawTarget<Color = BinaryColor>>(&self, target: &mut D, area: Rectangle) {
        write_name(target, self.name, area);
        draw_value(target, self.value, area.center(), area.size.width);
        draw_dots(target, self.row, self.rows, area);
    }
}

fn draw_value<D: DrawTarget<Color = BinaryColor>>(target: &mut D, value: &str, centre: Point, width: u32) {
    let (before, changing, after) = split_at_brackets(value);
    let shown = capitalized(&format!("{before}{}{after}", changing.unwrap_or_default()));
    let letters = letters_for(&shown, width);
    let shown = beginning_that_fits(letters, &shown, width);
    letters.draw_centred(target, &shown, centre);
    if let Some(changing) = changing {
        let left = centre.x - letters.width(&shown) as i32 / 2 + letters.width(before) as i32;
        let top = centre.y + letters.height as i32 / 2 + UNDERLINE_GAP;
        let right = (left + letters.width(changing) as i32).min(centre.x + width as i32 / 2);
        let underline = Rectangle::new(Point::new(left, top), Size::new((right - left).max(0) as u32, UNDERLINE_HEIGHT));
        let _ = underline.into_styled(PrimitiveStyle::with_fill(BinaryColor::On)).draw(target);
    }
}

/// The largest font that has the letters and the room.
fn letters_for(text: &str, width: u32) -> &'static Letters {
    [&TIME, &VALUE].into_iter().find(|letters| letters.has_all(text) && letters.width(text) <= width).unwrap_or(&LINE)
}

fn split_at_brackets(value: &str) -> (&str, Option<&str>, &str) {
    let split = value.split_once('[').and_then(|(before, rest)| rest.split_once(']').map(|(changing, after)| (before, changing, after)));
    split.map_or((value, None, ""), |(before, changing, after)| (before, Some(changing), after))
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

#[cfg(test)]
mod tests {
    use hal::display::{Frame, HEIGHT, WIDTH};

    use super::*;

    const AREA: Rectangle = Rectangle::new(Point::new(8, 8), Size::new(382, 224));

    fn render(value: &str) -> Frame {
        let mut frame = Frame::blank();
        OneChoice { name: "Wednesday", value, row: 2, rows: 8 }.draw(&mut frame, AREA);
        frame
    }

    #[test]
    fn nothing_is_drawn_outside_the_area() {
        for value in ["[00]:00", "00:[00]", "[off]", "always", "[A ringtone with a name far too long for one line of the screen]"] {
            let frame = render(value);
            for point in Rectangle::new(Point::zero(), Size::new(WIDTH.into(), HEIGHT.into())).points() {
                assert!(!frame.is_ink(point.x, point.y) || AREA.contains(point), "{value}: ink at {point}");
            }
        }
    }

    #[test]
    fn the_part_the_wheel_changes_is_underlined() {
        let frames = ["07:30", "[07]:30", "07:[30]"].map(render);
        assert!(frames[0] != frames[1] && frames[1] != frames[2] && frames[0] != frames[2]);
    }

    #[test]
    fn a_value_splits_at_its_brackets() {
        assert_eq!(split_at_brackets("07:[30]"), ("07:", Some("30"), ""));
        assert_eq!(split_at_brackets("off"), ("off", None, ""));
    }
}
