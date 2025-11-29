#![no_std]

pub const SHUFFLE_STEPS: usize = 65_536; // シャッフル回数。キリの良い回数

pub trait Randomize {
    type Error;

    fn new() -> Result<Self, Self::Error>
    where
        Self: Sized;
    fn generate(&mut self) -> u8;
}

#[derive(Copy, Clone)]
pub struct Tile {
    value: usize,
}

impl Tile {
    pub fn new(value: usize) -> Self {
        Self { value }
    }

    pub fn value(&self) -> usize {
        self.value
    }
}

pub const BOARD_WIDTH: usize = 4;
pub const BOARD_HEIGHT: usize = 4;
pub const TILES: usize = BOARD_WIDTH * BOARD_HEIGHT;

pub fn checked_add_in_range(lhs: usize, rhs: i8, upper_bound: isize) -> Option<usize> {
    let added = lhs as isize + rhs as isize;
    (0 <= added && added <= upper_bound).then(|| added as usize)
}

pub struct Point {
    pub x: usize,
    pub y: usize,
}

impl Point {
    pub fn new(x: usize, y: usize) -> Self {
        Self { x, y }
    }

    pub fn new_from_index(index: usize) -> Self {
        Self::new(index % BOARD_WIDTH, index / BOARD_WIDTH)
    }

    pub fn to_index(&self) -> usize {
        self.y * BOARD_WIDTH + self.x
    }
}

pub struct Board {
    tiles: [Option<Tile>; TILES],
}

impl Board {
    pub fn new() -> Self {
        let mut tiles = [None; TILES];
        for i in 0..(TILES - 1) {
            tiles[i] = Some(Tile::new(i));
        }
        tiles[TILES - 1] = None;

        Self { tiles }
    }

    pub fn get_tile_by_index(&self, index: usize) -> Option<&Tile> {
        self.tiles[index].as_ref()
    }

    pub fn get_tile_by_pos(&self, x: usize, y: usize) -> Option<&Tile> {
        let index = y * BOARD_WIDTH + x;
        self.get_tile_by_index(index)
    }

    fn get_empty_pos(&self) -> Point {
        Point::new_from_index(self.tiles.iter().position(|e| e.is_none()).unwrap())
    }

    fn swap_tile(&mut self, from: usize, to: usize) {
        self.tiles.swap(from, to);
    }

    fn move_empty(&mut self, dx: i8, dy: i8) -> bool {
        const MAX_WIDTH: isize = (BOARD_WIDTH - 1) as isize;
        const MAX_HEIGHT: isize = (BOARD_HEIGHT - 1) as isize;

        let empty_pos = self.get_empty_pos();

        let added_width: usize = match checked_add_in_range(empty_pos.x, dx, MAX_WIDTH) {
            Some(v) => v,
            None => return false,
        };

        let added_height = match checked_add_in_range(empty_pos.y, dy, MAX_HEIGHT) {
            Some(v) => v,
            None => return false,
        };

        let to = added_height * BOARD_WIDTH + added_width;
        self.swap_tile(empty_pos.to_index(), to);

        true
    }

    pub fn to_up(&mut self) -> bool {
        self.move_empty(0, 1) // タイルを上へ、アキマスを下へ
    }

    pub fn to_down(&mut self) -> bool {
        self.move_empty(0, -1) // タイルを下へ、アキマスを上へ
    }

    pub fn to_left(&mut self) -> bool {
        self.move_empty(1, 0) // タイルを左へ、アキマスを右へ
    }

    pub fn to_right(&mut self) -> bool {
        self.move_empty(-1, 0) // タイルを右へ、アキマスを左へ
    }
}

pub struct Game<R: Randomize> {
    board: Board,
    random: R,
    last_direction_index: usize,
}

impl<R> Game<R>
where
    R: Randomize,
{
    const DIRECTIONS: [fn(&mut Board) -> bool; 4] = [
        Board::to_up,
        Board::to_down,
        Board::to_left,
        Board::to_right,
    ];
    const INITIAL_LAST_DIRECTION_INDEX: usize = 1; // 最終入力が to_down だったことにする

    pub fn new() -> Result<Self, R::Error> {
        Ok(Self {
            board: Board::new(),
            random: R::new()?,
            last_direction_index: Self::INITIAL_LAST_DIRECTION_INDEX,
        })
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

    pub fn new_game(&mut self) {
        self.reset();
        self.shuffle();
    }

    pub fn move_up(&mut self) {
        self.board.to_up();
    }

    pub fn move_down(&mut self) {
        self.board.to_down();
    }

    pub fn move_left(&mut self) {
        self.board.to_left();
    }

    pub fn move_right(&mut self) {
        self.board.to_right();
    }

    fn get_reverse_direction_index(direction_index: usize) -> usize {
        direction_index ^ 0x01 // 下位 1bit を XOR すると逆方向になる (up, down, left, right を前提)
    }

    fn get_direction(&mut self) -> usize {
        loop {
            let rand = self.random.generate() as usize;
            let direction_index = rand & 0x03; // 下位 2bit を方向に使用

            // 直前の移動方向の逆でなければそのまま返す
            if direction_index != Self::get_reverse_direction_index(self.last_direction_index) {
                return direction_index;
            }

            // 逆方向でもたまには許可する。乱数の 3～5bit 目がすべて 0 なら許可
            if ((rand >> 3) & 0x07) == 0 {
                return direction_index;
            }

            // 逆方向なら別の方向を生成する
            continue;
        }
    }

    pub fn shuffle(&mut self) {
        for _ in 0..SHUFFLE_STEPS {
            let direction = self.get_direction();
            if Self::DIRECTIONS[direction](&mut self.board) {
                self.last_direction_index = direction;
            }
        }
    }

    pub fn is_solved(&self) -> bool {
        // 最後 (右下) がアキマスでなければ未解決
        if self.board.get_empty_pos().to_index() != (TILES - 1) {
            return false;
        }

        // タイルが正しい位置にないなら未解決
        for i in 0..(TILES - 1) {
            let tile = self.board.get_tile_by_index(i);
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
    fn test_checked_add_in_range() {
        let result = Board::checked_add_in_range(0, 0, 0);
        assert!(result.is_some());
        assert_eq!(0, result.unwrap());

        let result = Board::checked_add_in_range(1, 0, 0);
        assert!(result.is_none());

        let result = Board::checked_add_in_range(0, 1, 0);
        assert!(result.is_none());

        let result = Board::checked_add_in_range(1, 1, 0);
        assert!(result.is_none());

        let result = Board::checked_add_in_range(1, 0, 1);
        assert!(result.is_some());
        assert_eq!(1, result.unwrap());

        let result = Board::checked_add_in_range(1, 1, 1);
        assert!(result.is_none());

        let result = Board::checked_add_in_range(1, 1, 0);
        assert!(result.is_none());

        let result = Board::checked_add_in_range(0, -1, 1);
        assert!(result.is_none());

        let result = Board::checked_add_in_range(255, 1, 1);
        assert!(result.is_none());

        let result = Board::checked_add_in_range(254, 1, 255);
        assert!(result.is_some());
        assert_eq!(255, result.unwrap());

        let result = Board::checked_add_in_range(255, 1, 255);
        assert!(result.is_none());
    }

    #[test]
    fn test_move() {
        let mut manager = Board::new();

        let actual = manager.get_empty_pos();
        assert_eq!(BOARD_WIDTH * BOARD_HEIGHT - 1, actual.to_index());
        assert_eq!(BOARD_WIDTH - 1, actual.x);
        assert_eq!(BOARD_HEIGHT - 1, actual.y);

        // right
        {
            assert!(manager.to_right());

            // none pos
            let actual = manager.get_empty_pos();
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
            let actual = manager.get_empty_pos();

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
            let actual = manager.get_empty_pos();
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
            let actual = manager.get_empty_pos();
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
