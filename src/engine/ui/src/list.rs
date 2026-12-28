//! A list with more rows than the screen has room for.

use core::ops::Range;

pub fn rows_in_sight(count: usize, chosen: Option<usize>, fitting: usize) -> Range<usize> {
    let start = chosen.map_or(0, |chosen| (chosen + 1).saturating_sub(fitting)).min(count.saturating_sub(fitting));
    start..(start + fitting).min(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rows_shown_move_down_only_as_far_as_the_chosen_one_needs() {
        assert_eq!(rows_in_sight(3, Some(2), 5), 0..3);
        assert_eq!(rows_in_sight(7, None, 5), 0..5);
        assert_eq!(rows_in_sight(7, Some(4), 5), 0..5);
        assert_eq!(rows_in_sight(7, Some(5), 5), 1..6);
        assert_eq!(rows_in_sight(7, Some(6), 5), 2..7);
        assert_eq!(rows_in_sight(7, Some(9), 5), 2..7);
        assert!(rows_in_sight(7, Some(3), 0).is_empty());
    }
}
