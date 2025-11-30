#![no_std]
#![no_main]

use core::marker::PhantomData;
use core::{mem, panic, ptr, slice};
use puzzle_core::{BOARD_HEIGHT, BOARD_WIDTH, SHUFFLE_STEPS, TILES, checked_add_in_range};
use rgb::RGB8;
use rgb::alt::BGR8;
use uefi::prelude::*;
use uefi::proto::console::gop::{GraphicsOutput, ModeInfo, PixelFormat};
use uefi::proto::console::text::{Input, Key, ScanCode};
use uefi::proto::rng::Rng;

const BORDER_WIDTH: usize = 36;
const BORDER_HEIGHT: usize = 36;
const BASE_BPP: usize = 4; // UEFI を前提とする

const GLYPH_WIDTH: usize = 128;
const GLYPH_HEIGHT: usize = 128;
const TILE_WIDTH: usize = GLYPH_WIDTH;
const TILE_HEIGHT: usize = GLYPH_HEIGHT;
const TILE_BUFFER_SIZE: usize = TILE_WIDTH * TILE_HEIGHT * BASE_BPP;

type UefiGame = puzzle_core::Game<UefiRandom>; // 長いので型エイリアスを用意

// タイルに表示する文字の画像 (8bpp, グレースケール, 先頭は右下ビット)
static DIGITS_BMP8: &[u8] = include_bytes!("../../assets/tiles.bmp");
static mut TILE_BUFFER: [[u8; TILE_BUFFER_SIZE]; TILES] = [[0; TILE_BUFFER_SIZE]; TILES];

struct UefiRandom {
    buffer: [u8; SHUFFLE_STEPS - 1], // 1ずらして New Game 時に参照先を変える
    index: usize,
}

impl puzzle_core::Randomize for UefiRandom {
    type Error = uefi::Error;

    fn new() -> Result<Self, Self::Error> {
        let h_rng = match boot::get_handle_for_protocol::<Rng>() {
            Ok(h) => h,
            Err(e) => return Err(e),
        };

        let mut scoped_rng = match boot::open_protocol_exclusive::<Rng>(h_rng) {
            Ok(p) => p,
            Err(e) => return Err(e),
        };

        let mut buffer = [0u8; SHUFFLE_STEPS - 1];
        scoped_rng.get_rng(None, &mut buffer)?; // かなり遅いので初期化時に一度だけ呼んで乱数テーブルを作る
        Ok(Self { buffer, index: 0 })
    }

    fn generate(&mut self) -> u8 {
        let value = self.buffer[self.index];
        self.index = match checked_add_in_range(self.index, 1, (self.buffer.len() - 1) as isize) {
            Some(v) => v,
            None => 0,
        };
        value
    }
}

trait PixelOrder {
    fn from_rgb(r: u8, g: u8, b: u8) -> RGB8;
    fn from_u32(rgb_: u32) -> RGB8;

    fn to_u32(rgb8: RGB8) -> u32;
}

struct RgbOrder;
impl PixelOrder for RgbOrder {
    fn from_rgb(r: u8, g: u8, b: u8) -> RGB8 {
        RGB8::new(r, g, b)
    }

    fn from_u32(rgb_: u32) -> RGB8 {
        let r = (0xFF & rgb_) as u8;
        let g = ((0xFF00 & rgb_) >> 8) as u8;
        let b = ((0xFF0000 & rgb_) >> 16) as u8;
        Self::from_rgb(r, g, b)
    }

    fn to_u32(rgb8: RGB8) -> u32 {
        ((rgb8.r as u32) << 0) | ((rgb8.g as u32) << 8) | ((rgb8.b as u32) << 16)
    }
}

struct BgrOrder;
impl PixelOrder for BgrOrder {
    fn from_rgb(r: u8, g: u8, b: u8) -> RGB8 {
        BGR8::new_bgr(b, g, r).into()
    }

    fn from_u32(rgb_: u32) -> RGB8 {
        let b = (0xFF & rgb_) as u8;
        let g = ((0xFF00 & rgb_) >> 8) as u8;
        let r = ((0xFF0000 & rgb_) >> 16) as u8;
        Self::from_rgb(r, g, b)
    }

    fn to_u32(rgb8: RGB8) -> u32 {
        ((rgb8.b as u32) << 0) | ((rgb8.g as u32) << 8) | ((rgb8.r as u32) << 16)
    }
}

struct Brush {
    color: RGB8,
}

impl Brush {
    pub fn new(color: RGB8) -> Self {
        Self { color }
    }

    pub fn color(&self) -> RGB8 {
        self.color
    }
}

impl Default for Brush {
    fn default() -> Self {
        Self::new(RGB8::new(0, 0, 0))
    }
}

struct CtxInfo {
    pub width: usize,
    pub height: usize,
    pub stride: usize,
    pub current_brush: Brush,
}

impl CtxInfo {
    pub fn new(width: usize, height: usize, stride: usize) -> Self {
        Self {
            width,
            height,
            stride,
            current_brush: Brush::default(),
        }
    }

    pub fn new_from_gop(info: &ModeInfo) -> Self {
        Self::new(info.resolution().0, info.resolution().1, info.stride())
    }
}

fn calc_alpha(color: u8, dest: u8, alpha: u8) -> u8 {
    const HALF: u8 = 1 << (u8::BITS - 1); // 四捨五入用。Q0.8
    let c = (color as i32) * (alpha as i32) + (dest as i32) * (u8::MAX as i32 - (alpha as i32)); // アルファ合成の計算本体。Q9.8
    let r = c + HALF as i32; // 四捨五入用の 0.5 を加算。Q9.8
    ((r + (r >> u8::BITS)) >> u8::BITS) as u8 // (color * alpha + dest * (255 - alpha)) / 255 相当。Q8.0
}

fn get_glyph_by_index(bmp: &Bmp8, index: usize) -> (usize, usize, usize, usize) {
    let cell_width = bmp.width() / BOARD_WIDTH;
    let cell_height = bmp.height() / BOARD_HEIGHT;

    let i = index - 1;
    let cx = i % BOARD_WIDTH;
    let cy = i / BOARD_WIDTH;

    (cx * cell_width, cy * cell_height, cell_width, cell_height)
}

trait GraphicCtx<T: PixelOrder> {
    fn info(&self) -> &CtxInfo;
    fn info_mut(&mut self) -> &mut CtxInfo;

    fn width(&self) -> usize {
        self.info().width
    }

    fn height(&self) -> usize {
        self.info().height
    }

    fn bytes_per_pixel(&self) -> usize {
        BASE_BPP
    }

    fn stride(&self) -> usize {
        self.info().stride // ピクセル単位
    }

    fn raw_buffer(&self) -> &[u8];
    fn raw_buffer_mut(&mut self) -> &mut [u8];

    fn calc_pixel_index(&self, x: usize, y: usize) -> usize {
        y * self.stride() + x
    }
    fn calc_bytes_index(&self, x: usize, y: usize) -> usize {
        self.calc_pixel_index(x, y) * self.bytes_per_pixel()
    }

    fn set_pixel_by_bytes_index(&mut self, index: usize, color: RGB8) {
        let pixel = T::to_u32(color);
        unsafe {
            *(self.raw_buffer_mut().as_mut_ptr().add(index) as *mut u32) = pixel;
        }
    }

    fn clear(&mut self, color: RGB8) {
        let (_, pixels, _) = unsafe { self.raw_buffer_mut().align_to_mut::<u32>() }; // やはり UEFI 前提なので u32 固定
        pixels.fill(T::to_u32(color)); // memset() / FillMemory() 相当
    }

    fn set_pixel(&mut self, x: usize, y: usize, color: RGB8) {
        self.set_pixel_by_bytes_index(self.calc_bytes_index(x, y), color);
    }

    fn current_brush(&self) -> &Brush {
        &self.info().current_brush
    }
    fn current_brush_mut(&mut self) -> &mut Brush {
        &mut self.info_mut().current_brush
    }

    fn select_brush(&mut self, brush: Brush) -> Brush {
        mem::replace(&mut self.current_brush_mut(), brush)
    }

    fn draw_rectangle(&mut self, x: usize, y: usize, width: usize, height: usize) {
        let brush_color = self.current_brush().color();
        for j in y..(y + height) {
            for i in x..(x + width) {
                self.set_pixel(i, j, brush_color);
            }
        }
    }

    fn bitblt<Ctx: GraphicCtx<T>>(
        &mut self,
        x: usize,
        y: usize,
        width: usize,
        height: usize,
        src: &Ctx,
        src_x: usize,
        src_y: usize,
    ) {
        let bpp = self.bytes_per_pixel();
        let row_bytes = width * bpp;
        for row in 0..height {
            let src_offset = ((src_y + row) * src.stride() + src_x) * src.bytes_per_pixel();
            let dest_offset = ((y + row) * self.stride() + x) * bpp;
            let src_slice = &src.raw_buffer()[src_offset..src_offset + row_bytes];
            let dest_slice = &mut self.raw_buffer_mut()[dest_offset..dest_offset + row_bytes];
            dest_slice.copy_from_slice(src_slice);
        }
    }

    fn bitblt_bmp8_with_alpha(
        &mut self,
        x: usize,
        y: usize,
        width: usize,
        height: usize,
        src_bottom_up_bmp: &Bmp8,
        src_x: usize,
        src_y: usize,
        color: RGB8,
    ) {
        for row in 0..height {
            let src_row = src_bottom_up_bmp.height() - 1 - (src_y + row);
            let dest_row = y + row;

            let src_y_offset = src_row * src_bottom_up_bmp.row_bytes() + src_x;
            let dest_y_offset = (dest_row * self.stride() + x) * self.bytes_per_pixel();

            for col in 0..width {
                let alpha = src_bottom_up_bmp.alpha_from_palette(src_y_offset + col);
                if alpha == 0 {
                    continue; // 出力そのまま
                }

                let dest_bytes_offset = dest_y_offset + col * self.bytes_per_pixel();
                let dest_ptr = unsafe {
                    self.raw_buffer_mut().as_mut_ptr().add(dest_bytes_offset) as *mut u32
                };

                let out = if alpha < 255 {
                    let dest_u32 = unsafe { ptr::read_unaligned(dest_ptr) };
                    let dest_rgb = T::from_u32(dest_u32);

                    T::to_u32(RGB8::new(
                        calc_alpha(color.r, dest_rgb.r, alpha),
                        calc_alpha(color.g, dest_rgb.g, alpha),
                        calc_alpha(color.b, dest_rgb.b, alpha),
                    ))
                } else {
                    T::to_u32(color) // 入力そのまま
                };

                unsafe {
                    ptr::write_unaligned(dest_ptr, out);
                }
            }
        }
    }
}

struct GopCtx<T: PixelOrder> {
    frame_buffer: &'static mut [u8],
    info: CtxInfo,
    _pixel_order_marker: PhantomData<T>, // T を保持し続ける
}

impl<T> GopCtx<T>
where
    T: PixelOrder,
{
    pub fn new_from_gop(gop: &mut boot::ScopedProtocol<GraphicsOutput>) -> Self {
        let info = gop.current_mode_info();
        let ptr = gop.frame_buffer().as_mut_ptr();
        let frame_buffer = unsafe { slice::from_raw_parts_mut(ptr, gop.frame_buffer().size()) };

        Self {
            frame_buffer,
            info: CtxInfo::new_from_gop(&info),
            _pixel_order_marker: PhantomData,
        }
    }
}

impl<T> GraphicCtx<T> for GopCtx<T>
where
    T: PixelOrder,
{
    fn info(&self) -> &CtxInfo {
        &self.info
    }

    fn info_mut(&mut self) -> &mut CtxInfo {
        &mut self.info
    }

    fn raw_buffer(&self) -> &[u8] {
        &self.frame_buffer
    }

    fn raw_buffer_mut(&mut self) -> &mut [u8] {
        &mut self.frame_buffer
    }
}

struct TileCtx<T: PixelOrder> {
    buffer: *mut u8,
    info: CtxInfo,
    _pixel_order_marker: PhantomData<T>, // T を保持し続ける
}

impl<T> TileCtx<T>
where
    T: PixelOrder,
{
    pub fn new_for_index(index: usize) -> Self {
        Self {
            buffer: unsafe { core::ptr::addr_of_mut!(TILE_BUFFER[index]) as *mut u8 },
            info: CtxInfo::new(TILE_WIDTH, TILE_HEIGHT, TILE_WIDTH),
            _pixel_order_marker: PhantomData,
        }
    }
}

impl<T> GraphicCtx<T> for TileCtx<T>
where
    T: PixelOrder,
{
    fn info(&self) -> &CtxInfo {
        &self.info
    }

    fn info_mut(&mut self) -> &mut CtxInfo {
        &mut self.info
    }

    fn raw_buffer(&self) -> &[u8] {
        unsafe { slice::from_raw_parts(self.buffer, TILE_BUFFER_SIZE) }
    }

    fn raw_buffer_mut(&mut self) -> &mut [u8] {
        unsafe { slice::from_raw_parts_mut(self.buffer, TILE_BUFFER_SIZE) }
    }
}

struct GameSession<T: PixelOrder> {
    game: UefiGame,
    gop_ctx: GopCtx<T>,
    tile_ctx_array: [TileCtx<T>; TILES],
}

fn game_loop<T: PixelOrder>(session: &mut GameSession<T>) {
    system::with_stdin(|input| {
        loop {
            render::<T>(session);

            let mut events = [input.wait_for_key_event().unwrap()];
            boot::wait_for_event(&mut events).discard_errdata().unwrap();

            handle_key_event::<T>(input, session);
        }
    });
}

fn handle_key_event<T: PixelOrder>(input: &mut Input, session: &mut GameSession<T>) {
    let can_move = !session.game.is_solved();

    if let Ok(Some(key)) = input.read_key() {
        match key {
            Key::Printable(char) => match char.into() {
                'k' | 'w' if can_move => session.game.move_up(),
                'j' | 's' if can_move => session.game.move_down(),
                'h' | 'a' if can_move => session.game.move_left(),
                'l' | 'd' if can_move => session.game.move_right(),
                'n' => session.game.new_game(), // r だと誤爆しそうなので
                _ => {}
            },
            Key::Special(scan) => match scan {
                ScanCode::UP if can_move => session.game.move_up(),
                ScanCode::DOWN if can_move => session.game.move_down(),
                ScanCode::LEFT if can_move => session.game.move_left(),
                ScanCode::RIGHT if can_move => session.game.move_right(),
                _ => {}
            },
        }
    }
}

fn render<T: PixelOrder>(session: &mut GameSession<T>) {
    const BOARD_PIXEL_WIDTH: usize = BOARD_WIDTH * TILE_WIDTH;
    const BOARD_PIXEL_HEIGHT: usize = BOARD_HEIGHT * TILE_HEIGHT;

    let ctx = &mut session.gop_ctx;
    ctx.clear(RGB8::new(42, 53, 53));

    let half_view_width = ctx.width() / 2;
    let half_view_height = ctx.height() / 2;

    let brush = Brush::new(RGB8::new(82, 102, 102));
    let _ = ctx.select_brush(brush);

    // 外枠
    let board_offset_x = half_view_width - (BOARD_PIXEL_WIDTH + BORDER_WIDTH * 2) / 2;
    let board_offset_y = half_view_height - (BOARD_PIXEL_HEIGHT + BORDER_HEIGHT * 2) / 2;
    ctx.draw_rectangle(
        board_offset_x,
        board_offset_y,
        BOARD_PIXEL_WIDTH + BORDER_WIDTH * 2,
        BOARD_PIXEL_HEIGHT + BORDER_HEIGHT * 2,
    );

    // スライドさせるやつ
    let tile_offset_x = half_view_width - BOARD_PIXEL_WIDTH / 2;
    let tile_offset_y = half_view_height - BOARD_PIXEL_HEIGHT / 2;
    for r in 0..BOARD_HEIGHT {
        for c in 0..BOARD_WIDTH {
            let tile_x = tile_offset_x + c * TILE_WIDTH;
            let tile_y = tile_offset_y + r * TILE_HEIGHT;

            if let Some(tile_index) = session.game.board().get_tile_by_pos(c, r) {
                let tile_ctx = &session.tile_ctx_array[tile_index.value()];
                ctx.bitblt(tile_x, tile_y, TILE_WIDTH, TILE_HEIGHT, tile_ctx, 0, 0);
            } else if session.game.is_solved() {
                let tile_ctx = &session.tile_ctx_array[TILES - 1];
                ctx.bitblt(tile_x, tile_y, TILE_WIDTH, TILE_HEIGHT, tile_ctx, 0, 0);
            }
        }
    }
}

fn init_tiles<T: PixelOrder>(bmp: &Bmp8) -> [TileCtx<T>; TILES] {
    let mut array = [const { None }; TILES];

    for i in 0..TILES {
        let mut ctx = TileCtx::<T>::new_for_index(i);
        let (sx, sy, sw_cell, sh_cell) = get_glyph_by_index(bmp, i + 1);
        ctx.clear(RGB8::new(162, 204, 204));
        ctx.bitblt_bmp8_with_alpha(
            0,
            0,
            sw_cell,
            sh_cell,
            bmp,
            sx,
            sy,
            T::from_rgb(255, 255, 255),
        );
        array[i] = Some(ctx);
    }

    array.map(|x| x.unwrap())
}

#[entry]
fn main() -> Status {
    uefi::helpers::init().expect("initialize failed");

    let handle = match boot::get_handle_for_protocol::<GraphicsOutput>() {
        Ok(h) => h,
        Err(e) => return e.status(),
    };
    let mut gop = match boot::open_protocol_exclusive::<GraphicsOutput>(handle) {
        Ok(p) => p,
        Err(e) => return e.status(),
    };

    let mut game = match UefiGame::new() {
        Ok(r) => r,
        Err(s) => return s.status(),
    };
    game.shuffle();

    // 画面情報
    let bmp = Bmp8::parse_bmp8(DIGITS_BMP8).expect("bmp8 parse failed");
    let info = gop.current_mode_info();
    match info.pixel_format() {
        PixelFormat::Rgb => {
            type P = RgbOrder;
            let mut session = GameSession {
                game,
                gop_ctx: GopCtx::new_from_gop(&mut gop),
                tile_ctx_array: init_tiles::<P>(&bmp),
            };
            game_loop(&mut session);
        }
        PixelFormat::Bgr => {
            type P = BgrOrder;
            let mut session = GameSession {
                game,
                gop_ctx: GopCtx::new_from_gop(&mut gop),
                tile_ctx_array: init_tiles::<P>(&bmp),
            };
            game_loop(&mut session);
        }
        _ => panic!("Unsupported pixel format"),
    }

    Status::SUCCESS
}

struct Bmp8<'a> {
    width: usize,
    height: usize,
    row_bytes: usize,
    palette: &'a [u8],
    data: &'a [u8],
}

impl<'a> Bmp8<'a> {
    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn row_bytes(&self) -> usize {
        self.row_bytes
    }

    fn read_u32(b: &[u8], o: usize) -> u32 {
        u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
    }

    pub fn parse_bmp8(data: &'a [u8]) -> Option<Self> {
        // "BM" (Windows形式) を前提とする。詳細は BITMAPFILEHEADER 構造体を参照
        const BF_OFF_BITS_OFFSET: usize = 2 + 4 + 2 + 2; // 10

        let pixel_offset = Self::read_u32(data, BF_OFF_BITS_OFFSET) as usize;
        let dib_header_size = Self::read_u32(data, BF_OFF_BITS_OFFSET + 4) as usize;
        let width = Self::read_u32(data, BF_OFF_BITS_OFFSET + 8);
        let height = Self::read_u32(data, BF_OFF_BITS_OFFSET + 8 + 4);
        let row_bytes = (width + 3) & !0x03; // 4byte アライメント
        let need = pixel_offset.checked_add(row_bytes.checked_mul(height)? as usize)?;

        Some(Bmp8 {
            width: width as usize,
            height: height as usize,
            row_bytes: row_bytes as usize,
            palette: &data[(BF_OFF_BITS_OFFSET + 4 + dib_header_size)..pixel_offset],
            data: &data[pixel_offset..need],
        })
    }

    pub fn alpha_from_palette(&self, index: usize) -> u8 {
        let palette_index = self.data[index] as usize * 4;
        let m = core::cmp::max(self.palette[palette_index], self.palette[palette_index + 1]);
        core::cmp::max(m, self.palette[palette_index + 2])
    }
}

#[cfg(not(test))]
#[panic_handler]
fn panic_handler(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}
