#![no_std]

pub trait Randomize {
    fn new() -> Self;
    fn generate(&mut self) -> u8;
}

#[derive(Copy, Clone, Debug)]
pub struct Tile {
    value: u8,
}

impl Tile {
    pub fn new(value: u8) -> Self {
        Self { value }
    }

    pub fn value(&self) -> u8 {
        self.value
    }
}

pub const BOARD_WIDTH: u8 = 4;
pub const BOARD_HEIGHT: u8 = 4;

#[derive(Debug)]
pub struct Point {
    pub x: u8,
    pub y: u8,
}

impl Point {
    pub fn new(x: u8, y: u8) -> Self {
        Self { x, y }
    }

    pub fn new_from_index(index: u8) -> Self {
        Self::new(index % BOARD_WIDTH, index / BOARD_WIDTH)
    }

    pub fn to_index(&self) -> u8 {
        self.y * BOARD_WIDTH + self.x
    }
}

pub struct Board {
    tiles: [Option<Tile>; (BOARD_WIDTH * BOARD_HEIGHT) as usize],
}

impl Board {
    pub fn new() -> Self {
        const TOTAL: u8 = BOARD_WIDTH * BOARD_HEIGHT;

        let mut tiles = [None; TOTAL as usize];
        for i in 0..(TOTAL - 1) {
            tiles[i as usize] = Some(Tile::new(i as u8));
        }
        tiles[(TOTAL - 1) as usize] = None;

        Self { tiles }
    }

    pub fn get_tile_by_index(&self, index: usize) -> Option<&Tile> {
        self.tiles[index].as_ref()
    }

    pub fn get_tile_by_pos(&self, x: u8, y: u8) -> Option<&Tile> {
        let index = y * BOARD_WIDTH + x;
        self.get_tile_by_index(index as usize)
    }

    fn get_none_pos(&self) -> Point {
        Point::new_from_index(self.tiles.iter().position(|e| e.is_none()).unwrap() as u8)
    }

    fn swap_tile(&mut self, from: u8, to: u8) {
        self.tiles.swap(from as usize, to as usize);
    }

    #[inline(always)]
    fn add_with_overflowing(lhs: u8, rhs: i16, max: u8) -> (u8, bool) {
        const MIN: u8 = u8::MIN;
        let added = (lhs as i16) + rhs;
        (
            added.clamp(MIN as i16, max as i16) as u8,
            added > (max as i16) || added < (MIN as i16),
        )
    }

    fn to(&mut self, x: i8, y: i8) -> bool {
        let none_pos = self.get_none_pos();

        let (added_width, overflowed_width) =
            Self::add_with_overflowing(none_pos.x, x as i16, BOARD_WIDTH - 1);
        let (added_height, overflowed_height) =
            Self::add_with_overflowing(none_pos.y, y as i16, BOARD_HEIGHT - 1);

        if overflowed_width || overflowed_height {
            return false;
        }

        let to = added_height * BOARD_WIDTH + added_width;
        self.swap_tile(none_pos.to_index(), to);

        true
    }

    pub fn to_up(&mut self) -> bool {
        self.to(0, 1)
    }

    pub fn to_down(&mut self) -> bool {
        self.to(0, -1)
    }

    pub fn to_left(&mut self) -> bool {
        self.to(1, 0)
    }

    pub fn to_right(&mut self) -> bool {
        self.to(-1, 0)
    }
}

pub struct Game<T>
where
    T: Randomize,
{
    board: Board,
    random: T,
    last_direction_index: u8,
}

impl<T> Game<T>
where
    T: Randomize,
{
    const SHUFFLE_COUNT: u32 = 65_536; // シャッフル回数。キリの良い回数
    const DIRECTIONS: [fn(&mut Board) -> bool; 4] = [
        Board::to_up,
        Board::to_down,
        Board::to_left,
        Board::to_right,
    ];
    const INITIAL_LAST_DIRECTION_INDEX: u8 = 1; // 最終入力が to_down だったことにする

    pub fn new() -> Self {
        let board = Board::new();
        let random = T::new();

        Self {
            board,
            random,
            last_direction_index: Self::INITIAL_LAST_DIRECTION_INDEX,
        }
    }

    pub fn board(&self) -> &Board {
        &self.board
    }

    pub fn board_mut(&mut self) -> &mut Board {
        &mut self.board
    }

    pub fn reset(&mut self) {
        self.board = Board::new();
        self.last_direction_index = Self::INITIAL_LAST_DIRECTION_INDEX;
    }

    fn get_reverse_direction_index(direction_index: u8) -> u8 {
        direction_index ^ 0x01 // 下位 1bit を XOR すると逆方向になる (up, down, left, right を前提)
    }

    fn get_direction(&mut self) -> u8 {
        loop {
            let rand = self.random.generate();
            let direction_index = rand & 0x03; // 下位 2bit を方向に使用

            // 直前の移動方向の逆でなければそのまま返す
            if direction_index != Self::get_reverse_direction_index(self.last_direction_index) {
                return direction_index;
            }

            // 逆方向でもたまには許可する。上位 3bit がすべて 0 なら許可
            if ((rand >> 3) & 0x07) == 0 {
                return direction_index;
            }

            // 逆方向なら別の方向を生成する
            continue;
        }
    }

    pub fn shuffle(&mut self) {
        for _ in 0..Self::SHUFFLE_COUNT {
            let direction = self.get_direction();
            if Self::DIRECTIONS[direction as usize](&mut self.board) {
                self.last_direction_index = direction;
            }
        }
    }

    pub fn is_solved(&self) -> bool {
        const TOTAL: u8 = BOARD_WIDTH * BOARD_HEIGHT;

        // 最後 (右下) がアキマスでなければ未解決
        if self.board.get_none_pos().to_index() != (TOTAL - 1) {
            return false;
        }

        // タイルが正しい位置にないなら未解決
        for i in 0..(TOTAL - 1) {
            let tile = self.board.get_tile_by_index(i as usize);
            if tile.is_none() || tile.unwrap().value() != i {
                return false;
            }
        }

        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_add_with_overflowing() {
        let (added, overflowed) = Board::add_with_overflowing(0, 0, 0);
        assert!(!overflowed);
        assert_eq!(0, added);

        let (added, overflowed) = Board::add_with_overflowing(1, 0, 0);
        assert!(overflowed);
        assert_eq!(0, added);

        let (added, overflowed) = Board::add_with_overflowing(0, 1, 0);
        assert!(overflowed);
        assert_eq!(0, added);

        let (added, overflowed) = Board::add_with_overflowing(1, 1, 0);
        assert!(overflowed);
        assert_eq!(0, added);

        let (added, overflowed) = Board::add_with_overflowing(1, 0, 1);
        assert!(!overflowed);
        assert_eq!(1, added);

        let (added, overflowed) = Board::add_with_overflowing(1, 1, 1);
        assert!(overflowed);
        assert_eq!(1, added);

        let (added, overflowed) = Board::add_with_overflowing(1, 1, 0);
        assert!(overflowed);
        assert_eq!(0, added);

        let (added, overflowed) = Board::add_with_overflowing(0, -1, 1);
        assert!(overflowed);
        assert_eq!(0, added);

        let (added, overflowed) = Board::add_with_overflowing(255, 1, 1);
        assert!(overflowed);
        assert_eq!(1, added);

        let (added, overflowed) = Board::add_with_overflowing(1, 255, 1);
        assert!(overflowed);
        assert_eq!(1, added);

        let (added, overflowed) = Board::add_with_overflowing(254, 1, 255);
        assert!(!overflowed);
        assert_eq!(255, added);

        let (added, overflowed) = Board::add_with_overflowing(1, 254, 255);
        assert!(!overflowed);
        assert_eq!(255, added);
    }

    #[test]
    fn test_move() {
        let mut manager = Board::new();

        let actual = manager.get_none_pos();
        assert_eq!(BOARD_WIDTH * BOARD_HEIGHT - 1, actual.to_index());
        assert_eq!(BOARD_WIDTH - 1, actual.x);
        assert_eq!(BOARD_HEIGHT - 1, actual.y);

        // right
        {
            assert!(manager.to_right());

            // none pos
            let actual = manager.get_none_pos();
            assert_eq!(BOARD_WIDTH * BOARD_HEIGHT - 1 - 1, actual.to_index());
            assert_eq!(BOARD_WIDTH - 2, actual.x);
            assert_eq!(BOARD_HEIGHT - 1, actual.y);

            // tile pos
            let x = BOARD_WIDTH - 1;
            let y = BOARD_HEIGHT - 1;
            let actual = manager.get_tile_by_pos(x, y);
            assert!(actual.is_some());
            assert_eq!(14, actual.unwrap().value);
        }

        // down
        {
            assert!(manager.to_down());

            // none pos
            let actual = manager.get_none_pos();

            assert_eq!(BOARD_WIDTH * (BOARD_HEIGHT - 1) - 1 - 1, actual.to_index());
            assert_eq!(BOARD_WIDTH - 2, actual.x);
            assert_eq!(BOARD_HEIGHT - 2, actual.y);

            // tile pos
            let x = BOARD_WIDTH - 2;
            let y = BOARD_HEIGHT - 1;
            let actual = manager.get_tile_by_pos(x, y);
            assert!(actual.is_some());
            assert_eq!(10, actual.unwrap().value);
        }

        // left
        {
            assert!(manager.to_left());

            // none pos
            let actual = manager.get_none_pos();
            assert_eq!(BOARD_WIDTH * (BOARD_HEIGHT - 1) - 1, actual.to_index());
            assert_eq!(BOARD_WIDTH - 1, actual.x);
            assert_eq!(BOARD_HEIGHT - 2, actual.y);

            // tile pos
            let x = BOARD_WIDTH - 1 - 1;
            let y = BOARD_HEIGHT - 1 - 1;
            let actual = manager.get_tile_by_pos(x, y);
            assert!(actual.is_some());
            assert_eq!(11, actual.unwrap().value);
        }

        // up
        {
            assert!(manager.to_up());

            // none pos
            let actual = manager.get_none_pos();
            assert_eq!(BOARD_WIDTH * BOARD_HEIGHT - 1, actual.to_index());
            assert_eq!(BOARD_WIDTH - 1, actual.x);
            assert_eq!(BOARD_HEIGHT - 1, actual.y);

            // tile pos
            let x = BOARD_WIDTH - 1;
            let y = BOARD_HEIGHT - 1 - 1;
            let actual = manager.get_tile_by_pos(x, y);
            assert!(actual.is_some());
            assert_eq!(14, actual.unwrap().value);
        }
    }
}
