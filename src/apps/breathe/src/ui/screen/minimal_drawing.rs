use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Circle, PrimitiveStyle, Rectangle};
use ui::mark::Mark;
use ui::minimal_page::{draw_dots, write_line_below, write_name};

use super::ui_state::{BreathePage, Session};
use crate::domain::breathing::Fullness;

const BREATH: Size = Size::new(300, 84);
const PEN: u32 = 5;

/// One breath of the chosen rhythm, under its name.
pub fn draw<D: DrawTarget<Color = BinaryColor>>(page: &BreathePage, target: &mut D, area: Rectangle) {
    draw_breath(target, &page.breath, area.center());
    let Some((chosen, rhythm)) = page.rhythms.iter().enumerate().find(|(_, row)| row.mark == Mark::Chosen) else { return };
    write_name(target, rhythm.name, area);
    match page.session {
        Session::Resting => draw_dots(target, chosen, page.rhythms.len(), area),
        Session::Breathing { .. } => write_line_below(target, &page.session.status(page.language), area),
    }
}

/// A round pen at each step of the width, because thick lines leave notches where they meet.
fn draw_breath<D: DrawTarget<Color = BinaryColor>>(target: &mut D, breath: &[Fullness], centre: Point) {
    let empty_lungs = centre + Point::new(-(BREATH.width as i32) / 2, BREATH.height as i32 / 2);
    let sample_width = BREATH.width as f32 / breath.len().saturating_sub(1).max(1) as f32;
    let height = |fullness: Fullness| f32::from(fullness.as_percent()) * BREATH.height as f32 / 100.0;
    for (n, pair) in (0u16..).zip(breath.windows(2)) {
        let &[from, to] = pair else { continue };
        let steps = sample_width.ceil() as u16;
        for step in 0..=steps {
            let part = f32::from(step) / f32::from(steps);
            let x = (f32::from(n) + part) * sample_width;
            let y = height(from) + (height(to) - height(from)) * part;
            let at = empty_lungs + Point::new(x.round() as i32, -(y.round() as i32));
            let _ = Circle::with_center(at, PEN).into_styled(PrimitiveStyle::with_fill(BinaryColor::On)).draw(target);
        }
    }
}

#[cfg(test)]
mod tests {
    use domain::language::Language;
    use domain::sound::Volume;
    use hal::display::{Frame, HEIGHT, WIDTH};
    use ui_testing::references;

    use super::*;
    use crate::domain::breathing::Rhythm;
    use crate::ui::screen::one_breath;
    use crate::ui::screen::ui_state::RhythmRow;

    const AREA: Rectangle = Rectangle::new(Point::new(8, 8), Size::new(382, 224));

    fn page(session: Session) -> BreathePage {
        let row = |name, mark| RhythmRow { name, steps: "in 4, hold 7, out 8 s".into(), mark };
        BreathePage {
            language: Language::English,
            breath: one_breath(Rhythm::FourSevenEight),
            rhythms: [row("Coherence", Mark::Plain), row("4-7-8", Mark::Chosen), row("Square", Mark::Plain)],
            session,
            hint: "",
        }
    }

    fn breathing_for(minutes: u64) -> Session {
        Session::Breathing { minutes, volume: Volume::percent(30) }
    }

    fn render(state: &BreathePage) -> Frame {
        let mut frame = Frame::blank();
        draw(state, &mut frame, AREA);
        frame
    }

    #[test]
    fn nothing_is_drawn_outside_the_area() {
        for state in [page(Session::Resting), page(breathing_for(12)), page(breathing_for(123_456_789_012))] {
            let frame = render(&state);
            for point in Rectangle::new(Point::zero(), Size::new(WIDTH.into(), HEIGHT.into())).points() {
                assert!(!frame.is_ink(point.x, point.y) || AREA.contains(point), "{state:?}: ink at {point}");
            }
        }
    }

    #[test]
    fn a_rhythm_chosen_looks_as_its_reference() {
        references::check(&render(&page(Session::Resting)), env!("CARGO_MANIFEST_DIR"), "resting-minimal");
    }

    #[test]
    fn breathing_looks_as_its_reference() {
        references::check(&render(&page(breathing_for(12))), env!("CARGO_MANIFEST_DIR"), "breathing-minimal");
    }
}
