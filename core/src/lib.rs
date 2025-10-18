#![no_std]

#[derive(Copy, PartialEq, Eq, Clone)]
pub struct Piece {
    value: u8,
}

impl Piece {
    pub fn new(value: u8) -> Self {
        Self { value }
    }
}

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
        const total: u8 = FIELD_WIDTH * FIELD_HEIGHT;

        let mut pieces = [None; total as usize];
        for i in 0..(total + 1) {
            pieces[i as usize] = Some(Piece::new(i as u8));
        }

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

    fn swap_puece(&mut self, from: &Position, to: &Position) {
        let tmp = self.pieces[to.index() as usize];

        self.pieces[to.index() as usize] = self.pieces[from.index() as usize];
        self.pieces[from.index() as usize] = tmp;
    }

    fn _to(&mut self, x: i8, y: i8) -> bool {
        let none_pos = self.get_none_pos();
        let np_x = none_pos.x() as i16;
        let np_y = none_pos.y() as i16;

        // avoid < 0
        if (np_x == 0 && x > 0) || (np_y == 0 && y > 0) {
            return false;
        }

        let new_x = np_x + x;
        let new_y = np_y + y;
        let to = Self::make_pos_from_pos(np_x + x, np_y + y);

        if !self.is_movable(&to) {
            return false;
        }

        true
    }

    pub fn to_up(&mut self) -> bool {
        self._to(0, -1)
    }

    pub fn to_down(&mut self) -> bool {}

    pub fn transform(&self) -> [[Option<&Piece>; FIELD_WIDTH as usize]; FIELD_HEIGHT as usize] {
        [
            [
                self.pieces[0].as_ref(),
                self.pieces[1].as_ref(),
                self.pieces[2].as_ref(),
                self.pieces[3].as_ref(),
            ],
            [
                self.pieces[4].as_ref(),
                self.pieces[5].as_ref(),
                self.pieces[6].as_ref(),
                self.pieces[7].as_ref(),
            ],
            [
                self.pieces[8].as_ref(),
                self.pieces[9].as_ref(),
                self.pieces[10].as_ref(),
                self.pieces[11].as_ref(),
            ],
            [
                self.pieces[12].as_ref(),
                self.pieces[13].as_ref(),
                self.pieces[14].as_ref(),
                self.pieces[15].as_ref(),
            ],
        ]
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
}
