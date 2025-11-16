use crossterm::{
    event::{self, Event, KeyCode, KeyEvent},
    execute, terminal,
};
use rand::Rng;
use ratatui::{
    prelude::*,
    widgets::{Block, BorderType, Borders, Paragraph},
};
use std::io::{self, stdout};

use puzzle_core::{BOARD_HEIGHT, BOARD_WIDTH, Game, Randomize};

struct Random {
    rng: rand::rngs::ThreadRng,
}

impl Randomize for Random {
    fn new() -> Self {
        Self { rng: rand::rng() }
    }

    fn generate(&mut self) -> u8 {
        self.rng.random()
    }
}

type TuiGame = Game<Random>;

fn main() -> anyhow::Result<()> {
    let mut game = TuiGame::new();
    game.shuffle();

    // 端末セットアップ
    terminal::enable_raw_mode()?;
    let mut out = stdout();
    execute!(out, terminal::EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(out);
    let mut term = Terminal::new(backend)?;

    let res = game_loop(&mut term, &mut game);

    // 後始末
    terminal::disable_raw_mode()?;
    execute!(io::stdout(), terminal::LeaveAlternateScreen)?;

    res
}

fn game_loop(
    term: &mut Terminal<CrosstermBackend<std::io::Stdout>>,
    game: &mut TuiGame,
) -> anyhow::Result<()> {
    loop {
        term.draw(|f| render(f, game))?;

        // Esc または Enter で終了
        if event::poll(std::time::Duration::from_millis(50))? {
            if let Event::Key(k) = event::read()? {
                match k.code {
                    KeyCode::Esc | KeyCode::Enter => break,
                    _ => key_event(k, game),
                }
            }
        }
    }

    Ok(())
}

fn key_event(key: KeyEvent, game: &mut TuiGame) {
    let allow_move = !game.is_solved();

    match key.code {
        KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('w') => {
            if allow_move {
                game.board_mut().to_up();
            }
        }
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('s') => {
            if allow_move {
                game.board_mut().to_down();
            }
        }
        KeyCode::Left | KeyCode::Char('h') | KeyCode::Char('a') => {
            if allow_move {
                game.board_mut().to_left();
            }
        }
        KeyCode::Right | KeyCode::Char('l') | KeyCode::Char('d') => {
            if allow_move {
                game.board_mut().to_right();
            }
        }
        KeyCode::Char('n') => {
            game.reset();
            game.shuffle();
        }
        _ => {}
    }
}

fn render(f: &mut Frame, game: &TuiGame) {
    // ===== 設定 =====
    // ratatui は全体的に u16 で管理しているので u16 にキャストしておく
    const COLUMNS: u16 = BOARD_WIDTH as u16;
    const ROWS: u16 = BOARD_HEIGHT as u16;
    const CELL_WIDTH: u16 = 9; // 1マスの幅(文字)
    const CELL_HEIGHT: u16 = 5; // 1マスの高さ(文字)

    const OUTER_PADDING_WIDTH: u16 = 4; // グリッドの外側余白(左右)
    const OUTER_PADDING_HEIGHT: u16 = 2; // グリッドの外側余白(上下)

    // グリッド全体のサイズ
    let tile_width = COLUMNS * CELL_WIDTH;
    let tile_height = ROWS * CELL_HEIGHT;

    // 画面全体のサイズ
    let area = f.area();

    let fx = area
        .width
        .saturating_sub(tile_width + OUTER_PADDING_WIDTH * 2);
    let fy = area
        .height
        .saturating_sub(tile_height + OUTER_PADDING_HEIGHT * 2);
    let outer_rect = Rect {
        x: area.x + fx.div_euclid(2),
        y: area.y + fy.div_euclid(2),
        width: tile_width + OUTER_PADDING_WIDTH * 2,
        height: tile_height + OUTER_PADDING_HEIGHT * 2,
    };

    let mut outer = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded);

    if game.is_solved() {
        outer = outer.title(" Solved!! ").title_alignment(Alignment::Center);
    }

    f.render_widget(outer, outer_rect);

    // 画面中央にグリッド用Rectを配置
    let x = area.x + area.width.saturating_sub(tile_width).div_euclid(2);
    let y = area.y + area.height.saturating_sub(tile_height).div_euclid(2);
    let grid = Rect {
        x,
        y,
        width: tile_width,
        height: tile_height,
    };

    // 行を固定長で分割
    let row_chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(CELL_HEIGHT); ROWS as usize])
        .split(grid);

    let board = game.board();

    for (r, row) in row_chunks.iter().enumerate() {
        // 各行を固定長で4分割
        let column_chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(CELL_WIDTH); COLUMNS as usize])
            .split(*row);

        for (c, cell_rect) in column_chunks.iter().enumerate() {
            let index = r * (COLUMNS as usize) + c;
            let val = board.get_tile_by_index(index);
            if val.is_none() {
                continue;
            }

            // 枠線 (Block) を描く
            let block = Block::default().borders(Borders::ALL);
            // Block の内側にラベルを「水平センター & 垂直中央の1行」に描く
            let inner = block.inner(*cell_rect);
            f.render_widget(block, *cell_rect);

            // ラベル準備
            let label = format!("{:X}", val.unwrap().value() + 1);
            let paragraph = Paragraph::new(label).alignment(Alignment::Center);

            // 垂直中央の行 (高さ: 1) を作ってそこにラベルを描画
            let center_y = inner.y + inner.height.saturating_sub(1).div_euclid(2);
            let label_area = Rect {
                x: inner.x,
                y: center_y,
                width: inner.width,
                height: 1,
            };
            f.render_widget(paragraph, label_area);
        }
    }
}
