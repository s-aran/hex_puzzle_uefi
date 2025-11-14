use crossterm::{
    event::{self, Event, KeyCode, KeyEvent},
    execute, terminal,
};
use ratatui::{
    prelude::*,
    widgets::{Block, BorderType, Borders, Padding, Paragraph},
};
use std::{
    io::{self, stdout},
    process::id,
};

use core::Board;

fn main() -> anyhow::Result<()> {
    let mut board = Board::new();

    // 端末セットアップ
    terminal::enable_raw_mode()?;
    let mut out = stdout();
    execute!(out, terminal::EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(out);
    let mut term = Terminal::new(backend)?;

    loop {
        term.draw(|f| render(f, &mut board))?;

        // 何か1キーで終了
        if event::poll(std::time::Duration::from_millis(50))? {
            if let Event::Key(k) = event::read()? {
                match k.code {
                    KeyCode::Esc | KeyCode::Enter => break,
                    _ => event(k, &mut board),
                }
            }
        }
    }

    // 後始末
    terminal::disable_raw_mode()?;
    execute!(io::stdout(), terminal::LeaveAlternateScreen)?;
    Ok(())
}

fn event(key: KeyEvent, board: &mut Board) {
    match key.code {
        KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('w') => {
            board.to_up();
        }
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('s') => {
            board.to_down();
        }
        KeyCode::Left | KeyCode::Char('h') | KeyCode::Char('a') => {
            board.to_left();
        }
        KeyCode::Right | KeyCode::Char('l') | KeyCode::Char('d') => {
            board.to_right();
        }
        _ => {}
    }
}

fn render(f: &mut Frame, board: &mut Board) {
    // ===== 設定 =====
    const COLUMNS: u16 = 4;
    const ROWS: u16 = 4;
    const CELL_WIDTH: u16 = 9; // 1マスの幅(文字)
    const CELL_HEIGHT: u16 = 5; // 1マスの高さ(文字)

    const OUTER_PADDING_WIDTH: u16 = 4; // グリッドの外側余白(左右)
    const OUTER_PADDING_HEIGHT: u16 = 2; // グリッドの外側余白(上下)

    // グリッド全体のサイズ
    let piece_width = COLUMNS * CELL_WIDTH;
    let piece_height = ROWS * CELL_HEIGHT;

    // 画面全体のサイズ
    let area = f.area();

    let fx = area
        .width
        .saturating_sub(piece_width + OUTER_PADDING_WIDTH * 2);
    let fy = area
        .height
        .saturating_sub(piece_height + OUTER_PADDING_HEIGHT * 2);
    let outer_rect = Rect {
        x: area.x + fx.div_euclid(2),
        y: area.y + fy.div_euclid(2),
        width: piece_width + OUTER_PADDING_WIDTH * 2,
        height: piece_height + OUTER_PADDING_HEIGHT * 2,
    };

    let outer = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded);
    // .title(" 2025 Advent Calendar - Day 10 ")
    // .title_alignment(Alignment::Center);
    f.render_widget(outer.clone(), outer_rect);

    // 画面中央にグリッド用Rectを配置
    let x = area.x + area.width.saturating_sub(piece_width).div_euclid(2);
    let y = area.y + area.height.saturating_sub(piece_height).div_euclid(2);
    let grid = Rect {
        x,
        y,
        width: piece_width,
        height: piece_height,
    };

    // 行を固定長で4分割
    let row_chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(
            (0..ROWS)
                .map(|_| Constraint::Length(CELL_HEIGHT))
                .collect::<Vec<_>>(),
        )
        .split(grid);

    // サンプルの数値(15パズル風: 1..15, 空白=16)
    // 実際はここをゲーム状態に差し替えればOK

    for (r, row) in row_chunks.iter().enumerate() {
        // 各行を固定長で4分割
        let col_chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints(
                (0..COLUMNS)
                    .map(|_| Constraint::Length(CELL_WIDTH))
                    .collect::<Vec<_>>(),
            )
            .split(*row);

        for (c, cell_rect) in col_chunks.iter().enumerate() {
            let idx = (r as u16) * COLUMNS + (c as u16);
            let val = board.get_piece_by_index(idx as usize);
            if val.is_none() {
                continue;
            }

            // まず枠線(Block)を描く
            let block = Block::default().borders(Borders::ALL);
            f.render_widget(block.clone(), *cell_rect);

            // Blockの内側に、数字を「水平センター & 垂直中央の1行」に描く
            let inner = block.inner(*cell_rect);
            if inner.width > 0 && inner.height > 0 {
                let text = format!("{:X}", val.unwrap().value());

                let p = Paragraph::new(text).alignment(Alignment::Center);

                // 垂直中央の行(高さ=1)を作ってそこにParagraphを描画
                let mid_y = inner.y + inner.height.saturating_sub(1).div_euclid(2);
                let text_area = Rect {
                    x: inner.x,
                    y: mid_y,
                    width: inner.width,
                    height: 1,
                };
                f.render_widget(p, text_area);
            }
        }
    }
}
