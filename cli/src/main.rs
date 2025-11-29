use crossterm::{
    event::{self, Event, KeyCode, KeyEvent},
    execute, terminal,
};
use rand::Rng;
use ratatui::{
    prelude::*,
    widgets::{Block, BorderType, Borders, Paragraph},
};

use puzzle_core::{BOARD_HEIGHT, BOARD_WIDTH, Game, Randomize};

struct PuzzleRandom {
    rng: rand::rngs::ThreadRng,
}

impl Randomize for PuzzleRandom {
    type Error = (); // 失敗しないので考慮しない

    fn new() -> Result<Self, Self::Error> {
        Ok(Self { rng: rand::rng() })
    }

    fn generate(&mut self) -> u8 {
        self.rng.random()
    }
}

type TuiGame = Game<PuzzleRandom>; // 長いので型エイリアスを用意

fn main() -> anyhow::Result<()> {
    let mut game = TuiGame::new().unwrap();
    game.new_game();

    // 端末セットアップ
    terminal::enable_raw_mode()?;
    let mut out = std::io::stdout();
    execute!(out, terminal::EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(out);
    let mut term = Terminal::new(backend)?;

    let result = game_loop(&mut term, &mut game); // ゲームループ

    // 後始末
    terminal::disable_raw_mode()?;
    execute!(std::io::stdout(), terminal::LeaveAlternateScreen)?;

    result
}

fn game_loop(
    term: &mut Terminal<CrosstermBackend<std::io::Stdout>>,
    game: &mut TuiGame,
) -> anyhow::Result<()> {
    loop {
        term.draw(|f| render(f, game))?;

        if event::poll(std::time::Duration::from_millis(50))? {
            if let Event::Key(k) = event::read()? {
                match k.code {
                    KeyCode::Esc | KeyCode::Enter => break,
                    _ => handle_key_event(k, game),
                }
            }
        }
    }

    Ok(())
}

fn handle_key_event(key: KeyEvent, game: &mut TuiGame) {
    let can_move = !game.is_solved();

    match key.code {
        KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('w') if can_move => game.move_up(),
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('s') if can_move => game.move_down(),
        KeyCode::Left | KeyCode::Char('h') | KeyCode::Char('a') if can_move => game.move_left(),
        KeyCode::Right | KeyCode::Char('l') | KeyCode::Char('d') if can_move => game.move_right(),
        KeyCode::Char('n') => game.new_game(), // r だと誤爆しそうなので
        _ => {}
    }
}

fn render(frame: &mut Frame, game: &TuiGame) {
    // セルサイズ (文字数)
    const CELL_WIDTH: u16 = 9;
    const CELL_HEIGHT: u16 = 5;

    // パディング
    const PADDING_WIDTH: u16 = 4;
    const PADDING_HEIGHT: u16 = 2;

    // グリッドサイズ
    const GRID_WIDTH: u16 = (BOARD_WIDTH as u16) * CELL_WIDTH;
    const GRID_HEIGHT: u16 = (BOARD_HEIGHT as u16) * CELL_HEIGHT;
    const OUTER_GRID_WIDTH: u16 = GRID_WIDTH + PADDING_WIDTH * 2;
    const OUTER_GRID_HEIGHT: u16 = GRID_HEIGHT + PADDING_HEIGHT * 2;

    let area = frame.area(); // 画面全体のサイズ

    let offset_x = area.width.saturating_sub(OUTER_GRID_WIDTH);
    let offset_y = area.height.saturating_sub(OUTER_GRID_HEIGHT);
    let outer_rect = Rect {
        x: area.x + offset_x / 2,
        y: area.y + offset_y / 2,
        width: OUTER_GRID_WIDTH,
        height: OUTER_GRID_HEIGHT,
    };

    let mut outer = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded);

    if game.is_solved() {
        outer = outer.title(" Solved!! ").title_alignment(Alignment::Center);
    }

    frame.render_widget(outer, outer_rect);

    // 画面中央に配置
    let grid = Rect {
        x: area.x + area.width.saturating_sub(GRID_WIDTH) / 2,
        y: area.y + area.height.saturating_sub(GRID_HEIGHT) / 2,
        width: GRID_WIDTH,
        height: GRID_HEIGHT,
    };

    // 行を固定長で分割
    let row_chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(CELL_HEIGHT); BOARD_HEIGHT as usize])
        .split(grid);

    for (r, row) in row_chunks.iter().enumerate() {
        // 各行を固定長で4分割
        let column_chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(CELL_WIDTH); BOARD_WIDTH as usize])
            .split(*row);

        for (c, cell_rect) in column_chunks.iter().enumerate() {
            if let Some(tile) = game.board().get_tile_by_pos(c, r) {
                let block = Block::default().borders(Borders::ALL);
                // block を描画させると所有権が移動する (ボローチェッカーが怒る) ので必要な情報を先に得ておく
                let inner = block.inner(*cell_rect);

                // block を描画
                frame.render_widget(block, *cell_rect);

                // 中央揃えの行を作ってそこにラベルを描画
                let label = format!("{:X}", tile.value() + 1);
                let paragraph = Paragraph::new(label).alignment(Alignment::Center);
                let label_area = Rect {
                    x: inner.x,
                    y: inner.y + inner.height.saturating_sub(1) / 2,
                    width: inner.width,
                    height: 1,
                };
                frame.render_widget(paragraph, label_area);
            }
        }
    }
}
