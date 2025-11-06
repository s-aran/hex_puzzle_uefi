// #![no_std]

#[derive(Copy, PartialEq, Eq, Debug, Clone)]
pub struct Piece {
    value: u8,
}

impl Piece {
    pub fn new(value: u8) -> Self {
        Self { value }
    }

    pub fn value(&self) -> u8 {
        self.value
    }
}

#[derive(Debug)]
pub(crate) struct Position {
    x: u8,
    y: u8,
    index: u8,
}

impl Position {
    pub fn new(x: u8, y: u8, index: u8) -> Self {
        Self { x, y, index }
    }

    pub(crate) fn x(&self) -> u8 {
        self.x
    }

    pub(crate) fn y(&self) -> u8 {
        self.y
    }

    pub(crate) fn index(&self) -> u8 {
        self.index
    }
}

const FIELD_WIDTH: u8 = 4;
const FIELD_HEIGHT: u8 = 4;

pub struct PieceManager {
    pieces: [Option<Piece>; 16],
}

impl PieceManager {
    pub fn new() -> Self {
        const TOTAL: u8 = FIELD_WIDTH * FIELD_HEIGHT;

        let mut pieces = [None; TOTAL as usize];
        for i in 0..(TOTAL - 1) {
            pieces[i as usize] = Some(Piece::new(i as u8));
        }
        pieces[(TOTAL - 1) as usize] = None;

        Self { pieces }
    }

    fn make_pos_from_index(index: u8) -> Position {
        let x = index % FIELD_WIDTH;
        let y = index / FIELD_HEIGHT;

        Position::new(x, y, index)
    }

    fn make_pos_from_pos(x: u8, y: u8) -> Position {
        let index = y * FIELD_HEIGHT + x;

        Position::new(x, y, index)
    }

    fn get_piece_by_pos(&self, x: u8, y: u8) -> Option<&Piece> {
        let index = y * FIELD_HEIGHT + x;
        self.pieces[index as usize].as_ref()
    }

    fn get_none_pos(&self) -> Position {
        let index = self.pieces.iter().position(|e| e.is_none()).unwrap() as u8;

        Self::make_pos_from_index(index)
    }

    fn is_movable(&self, to: &Position) -> bool {
        self.pieces[to.index() as usize].is_none()
    }

    fn swap_piece(&mut self, from: &Position, to: &Position) {
        let tmp = self.pieces[to.index() as usize];

        self.pieces[to.index() as usize] = self.pieces[from.index() as usize];
        self.pieces[from.index() as usize] = tmp;
    }

    #[inline(always)]
    fn add_with_overflowing(lhs: u8, rhs: i16, max: u8) -> (u8, bool) {
        const MIN: u8 = 0;
        let added = (lhs as i16) + rhs;
        let overflowed = added > (max as i16) || added < (MIN as i16);
        (added.clamp(MIN as i16, max as i16) as u8, overflowed)
    }

    fn to(&mut self, x: i8, y: i8) -> bool {
        let none_pos = self.get_none_pos();

        let (added_width, overflowed_width) =
            Self::add_with_overflowing(none_pos.x(), x as i16, FIELD_WIDTH);
        let (added_height, overflowed_height) =
            Self::add_with_overflowing(none_pos.y(), y as i16, FIELD_HEIGHT);

        if overflowed_width || overflowed_height {
            return false;
        }

        let to = Self::make_pos_from_pos(added_width, added_height);

        // if !self.is_movable(&to) {
        //     return false;
        // }

        self.swap_piece(&none_pos, &to);

        true
    }

    pub fn to_up(&mut self) -> bool {
        self.to(0, -1)
    }

    pub fn to_down(&mut self) -> bool {
        self.to(0, 1)
    }

    pub fn to_left(&mut self) -> bool {
        self.to(-1, 0)
    }

    pub fn to_right(&mut self) -> bool {
        self.to(1, 0)
    }

    pub fn transform(&self) -> [[Option<&Piece>; FIELD_WIDTH as usize]; FIELD_HEIGHT as usize] {
        let mut result: [[Option<&Piece>; FIELD_WIDTH as usize]; FIELD_HEIGHT as usize] =
            [[None; FIELD_WIDTH as usize]; FIELD_HEIGHT as usize];

        for y in 0..FIELD_HEIGHT {
            for x in 0..FIELD_WIDTH {
                let i = (y * FIELD_HEIGHT) as usize + x as usize;
                result[y as usize][x as usize] = self.pieces[i].as_ref();
            }
        }

        result
    }
}

pub fn add(left: u64, right: u64) -> u64 {
    left + right
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_works() {
        let result = add(2, 2);
        assert_eq!(result, 4);
    }

    #[test]
    fn test_transform() {
        let manager = PieceManager::new();

        assert!(manager.pieces.len() > 0);
        assert_eq!((FIELD_WIDTH * FIELD_HEIGHT) as usize, manager.pieces.len());
        for i in 0..(FIELD_WIDTH * FIELD_HEIGHT - 1) {
            assert!(manager.pieces[i as usize].is_some());
            assert_eq!(i, manager.pieces[i as usize].unwrap().value());
        }

        assert!(manager.pieces[(FIELD_WIDTH * FIELD_HEIGHT) as usize - 1].is_none());

        let transformed = manager.transform();

        assert!(transformed.len() > 0);
        assert_eq!(FIELD_HEIGHT as usize, transformed.len());
        for y in 0..FIELD_HEIGHT {
            assert_eq!(FIELD_WIDTH as usize, transformed[y as usize].len());
            for x in 0..FIELD_WIDTH {
                let i = FIELD_HEIGHT * y + x;
                let e = manager.pieces[i as usize];
                let a = transformed[x as usize][y as usize];
                assert_eq!(e.is_some(), a.is_some());
            }
        }
    }

    #[test]
    fn test_add_with_overflowing() {
        let (added, overflowed) = PieceManager::add_with_overflowing(0, 0, 0);
        assert!(!overflowed);
        assert_eq!(0, added);

        let (added, overflowed) = PieceManager::add_with_overflowing(1, 0, 0);
        assert!(overflowed);
        assert_eq!(0, added);

        let (added, overflowed) = PieceManager::add_with_overflowing(0, 1, 0);
        assert!(overflowed);
        assert_eq!(0, added);

        let (added, overflowed) = PieceManager::add_with_overflowing(1, 1, 0);
        assert!(overflowed);
        assert_eq!(0, added);

        let (added, overflowed) = PieceManager::add_with_overflowing(1, 0, 1);
        assert!(!overflowed);
        assert_eq!(1, added);

        let (added, overflowed) = PieceManager::add_with_overflowing(1, 1, 1);
        assert!(overflowed);
        assert_eq!(1, added);

        let (added, overflowed) = PieceManager::add_with_overflowing(1, 1, 0);
        assert!(overflowed);
        assert_eq!(0, added);

        let (added, overflowed) = PieceManager::add_with_overflowing(0, -1, 1);
        assert!(overflowed);
        assert_eq!(0, added);

        let (added, overflowed) = PieceManager::add_with_overflowing(255, 1, 1);
        assert!(overflowed);
        assert_eq!(1, added);

        let (added, overflowed) = PieceManager::add_with_overflowing(1, 255, 1);
        assert!(overflowed);
        assert_eq!(1, added);

        let (added, overflowed) = PieceManager::add_with_overflowing(254, 1, 255);
        assert!(!overflowed);
        assert_eq!(255, added);

        let (added, overflowed) = PieceManager::add_with_overflowing(1, 254, 255);
        assert!(!overflowed);
        assert_eq!(255, added);
    }

    #[test]
    fn test_make_pos_from_index() {
        let pos = PieceManager::make_pos_from_index(0);
        assert_eq!(0, pos.x());
        assert_eq!(0, pos.y());
        assert_eq!(0, pos.index());

        let pos = PieceManager::make_pos_from_index(1);
        assert_eq!(1, pos.x());
        assert_eq!(0, pos.y());
        assert_eq!(1, pos.index());

        let pos = PieceManager::make_pos_from_index(3);
        assert_eq!(3, pos.x());
        assert_eq!(0, pos.y());
        assert_eq!(3, pos.index());

        let pos = PieceManager::make_pos_from_index(4);
        assert_eq!(0, pos.x());
        assert_eq!(1, pos.y());
        assert_eq!(4, pos.index());

        let pos = PieceManager::make_pos_from_index(5);
        assert_eq!(1, pos.x());
        assert_eq!(1, pos.y());
        assert_eq!(5, pos.index());

        let pos = PieceManager::make_pos_from_index(7);
        assert_eq!(3, pos.x());
        assert_eq!(1, pos.y());
        assert_eq!(7, pos.index());

        let pos = PieceManager::make_pos_from_index(8);
        assert_eq!(0, pos.x());
        assert_eq!(2, pos.y());
        assert_eq!(8, pos.index());

        let pos = PieceManager::make_pos_from_index(9);
        assert_eq!(1, pos.x());
        assert_eq!(2, pos.y());
        assert_eq!(9, pos.index());

        let pos = PieceManager::make_pos_from_index(10);
        assert_eq!(2, pos.x());
        assert_eq!(2, pos.y());
        assert_eq!(10, pos.index());
    }

    #[test]
    fn test_move() {
        let mut manager = PieceManager::new();

        let actual = manager.get_none_pos();
        assert_eq!(FIELD_WIDTH * FIELD_HEIGHT - 1, actual.index);
        assert_eq!(FIELD_WIDTH - 1, actual.x);
        assert_eq!(FIELD_HEIGHT - 1, actual.y);

        // left
        {
            assert!(manager.to_left());

            // none pos
            let actual = manager.get_none_pos();
            assert_eq!(FIELD_WIDTH * FIELD_HEIGHT - 1 - 1, actual.index);
            assert_eq!(FIELD_WIDTH - 2, actual.x);
            assert_eq!(FIELD_HEIGHT - 1, actual.y);

            // piece pos
            let x = FIELD_WIDTH - 1;
            let y = FIELD_HEIGHT - 1;
            let actual = manager.get_piece_by_pos(x, y);
            assert!(actual.is_some());
            assert_eq!(14, actual.unwrap().value);
        }

        // up
        {
            assert!(manager.to_up());

            // none pos
            let actual = manager.get_none_pos();
            assert_eq!(FIELD_WIDTH * (FIELD_HEIGHT - 1) - 1 - 1, actual.index);
            assert_eq!(FIELD_WIDTH - 2, actual.x);
            assert_eq!(FIELD_HEIGHT - 2, actual.y);

            // piece pos
            let x = FIELD_WIDTH - 2;
            let y = FIELD_HEIGHT - 1;
            let actual = manager.get_piece_by_pos(x, y);
            assert!(actual.is_some());
            assert_eq!(10, actual.unwrap().value);
        }

        // right
        {
            assert!(manager.to_right());

            // none pos
            let actual = manager.get_none_pos();
            assert_eq!(FIELD_WIDTH * (FIELD_HEIGHT - 1) - 1, actual.index);
            assert_eq!(FIELD_WIDTH - 1, actual.x);
            assert_eq!(FIELD_HEIGHT - 2, actual.y);

            // piece pos
            let x = FIELD_WIDTH - 1 - 1;
            let y = FIELD_HEIGHT - 1 - 1;
            let actual = manager.get_piece_by_pos(x, y);
            assert!(actual.is_some());
            assert_eq!(11, actual.unwrap().value);
        }

        // down
        {
            assert!(manager.to_down());

            // none pos
            let actual = manager.get_none_pos();
            assert_eq!(FIELD_WIDTH * FIELD_HEIGHT - 1, actual.index);
            assert_eq!(FIELD_WIDTH - 1, actual.x);
            assert_eq!(FIELD_HEIGHT - 1, actual.y);

            // piece pos
            let x = FIELD_WIDTH - 1;
            let y = FIELD_HEIGHT - 1 - 1;
            let actual = manager.get_piece_by_pos(x, y);
            assert!(actual.is_some());
            assert_eq!(14, actual.unwrap().value);
        }

        {
            let expected = [
                [Some(0), Some(1), Some(2), Some(3)],
                [Some(4), Some(5), Some(6), Some(7)],
                [Some(8), Some(9), Some(11), Some(14)],
                [Some(12), Some(13), Some(10), None],
            ];
            let actual = manager.transform();

            assert_eq!(FIELD_HEIGHT as usize, actual.len());
            for y in 0..FIELD_HEIGHT {
                for x in 0..FIELD_WIDTH {
                    let e = expected[x as usize][y as usize];
                    let a = actual[x as usize][y as usize];
                    assert_eq!(e.is_some(), a.is_some());
                    println!("{},{}: {:?} vs {},{}: {:?}", x, y, a, x, y, e);
                }
            }

            for i in 0..(FIELD_HEIGHT - 1) {
                for j in 0..(FIELD_WIDTH - 1) {
                    let e = expected[i as usize][j as usize];
                    let a = actual[i as usize][j as usize];
                    assert_eq!(e.unwrap(), a.unwrap().value);
                }
            }

            let e = expected[FIELD_WIDTH as usize - 1][FIELD_HEIGHT as usize - 1];
            let a = actual[FIELD_WIDTH as usize - 1][FIELD_HEIGHT as usize - 1];
            assert_eq!(e.is_none(), a.is_none());
        }
    }
}
