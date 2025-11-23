#![no_std]
#![no_main]

use core::marker::PhantomData;
use core::{mem, panic, ptr, slice};
use puzzle_core::{Game, Randomize};
use rgb::RGB8;
use rgb::alt::BGR8;
use uefi::boot;
use uefi::boot::ScopedProtocol;
use uefi::prelude::*;
use uefi::proto::console::gop::{GraphicsOutput, ModeInfo, PixelFormat};
use uefi::proto::rng::Rng;

const BORDER_WIDTH: usize = 36;
const BORDER_HEIGHT: usize = 36;
const BASE_BPP: usize = 4; // UEFI を前提とする

const GLYPH_WIDTH: usize = 128;
const GLYPH_HEIGHT: usize = 128;
const TILE_WIDTH: usize = GLYPH_WIDTH;
const TILE_HEIGHT: usize = GLYPH_HEIGHT;
const TILE_BUFFER_SIZE: usize = TILE_WIDTH * TILE_HEIGHT * BASE_BPP;
const BOARD_BUFFER_SIZE: usize = TILE_BUFFER_SIZE * (puzzle_core::TILES);

type UefiGame = Game<UefiRandom>;

// ピースに表示する文字の画像 (8bppグレースケール)
static DIGITS_BMP8: &[u8] = include_bytes!("../../assets/pieces.bmp");
// static mut TILE_BUFFER: [u8; TILE_BUFFER_SIZE ] = [0; TILE_BUFFER_SIZE ];
static mut BOARD_BUFFER: [[u8; BOARD_BUFFER_SIZE]; puzzle_core::TILES] =
    [[0; BOARD_BUFFER_SIZE]; puzzle_core::TILES];

struct UefiRandom {
    scoped_rng: ScopedProtocol<Rng>,
}

impl Randomize for UefiRandom {
    type Error = uefi::Error;

    fn new() -> Result<Self, Self::Error> {
        let h_rng = match boot::get_handle_for_protocol::<Rng>() {
            Ok(h) => h,
            Err(e) => return Err(e),
        };

        let scoped_rng = match boot::open_protocol_exclusive::<Rng>(h_rng) {
            Ok(p) => p,
            Err(e) => return Err(e),
        };

        Ok(Self { scoped_rng })
    }

    fn generate(&mut self) -> u8 {
        let mut buf = [0u8; 1];
        let _ = self
            .scoped_rng
            .get_rng(None, &mut buf)
            .expect("RNG get_rng() failed");
        buf[0]
    }
}

trait PixelOrder {
    fn from_rgb(r: u8, g: u8, b: u8) -> RGB8;
    fn from_u32(rgb_: u32) -> RGB8;

    fn to_rgb4(rgb8: RGB8) -> (u8, u8, u8, u8);
    fn to_u32(rgb8: RGB8) -> u32;
}

struct RgbOrder;
impl PixelOrder for RgbOrder {
    #[inline]
    fn from_rgb(r: u8, g: u8, b: u8) -> RGB8 {
        RGB8::new(r, g, b)
    }

    #[inline]
    fn from_u32(rgb_: u32) -> RGB8 {
        let r = (0xFF & rgb_) as u8;
        let g = ((0xFF00 & rgb_) >> 8) as u8;
        let b = ((0xFF0000 & rgb_) >> 16) as u8;
        Self::from_rgb(r, g, b)
    }

    #[inline]
    fn to_rgb4(rgb8: RGB8) -> (u8, u8, u8, u8) {
        (rgb8.r, rgb8.g, rgb8.b, 0)
    }

    #[inline]
    fn to_u32(rgb8: RGB8) -> u32 {
        ((rgb8.r as u32) << 0) | ((rgb8.g as u32) << 8) | ((rgb8.b as u32) << 16)
    }
}

struct BgrOrder;
impl PixelOrder for BgrOrder {
    #[inline]
    fn from_rgb(r: u8, g: u8, b: u8) -> RGB8 {
        BGR8::new_bgr(b, g, r).into()
    }

    #[inline]
    fn from_u32(rgb_: u32) -> RGB8 {
        let b = (0xFF & rgb_) as u8;
        let g = ((0xFF00 & rgb_) >> 8) as u8;
        let r = ((0xFF0000 & rgb_) >> 16) as u8;
        Self::from_rgb(r, g, b)
    }

    #[inline]
    fn to_rgb4(rgb8: RGB8) -> (u8, u8, u8, u8) {
        (rgb8.b, rgb8.g, rgb8.r, 0)
    }

    #[inline]
    fn to_u32(rgb8: RGB8) -> u32 {
        ((rgb8.b as u32) << 0) | ((rgb8.g as u32) << 8) | ((rgb8.r as u32) << 16)
    }
}

#[derive(Default, Copy, Clone)]
pub(crate) struct Point {
    x: usize,
    y: usize,
}

#[derive(Copy, Clone)]
pub(crate) struct Brush {
    color: Option<RGB8>,
}

impl Brush {
    pub fn new(color: RGB8) -> Self {
        Self { color: Some(color) }
    }

    pub fn get_color(&self) -> Option<RGB8> {
        self.color
    }
}

impl Default for Brush {
    fn default() -> Self {
        Self::new(RGB8::new(0, 0, 0))
    }
}

#[derive(Copy, Clone)]
struct CtxInfo {
    pub width: usize,
    pub height: usize,
    pub stride: usize,

    pub current_pos: Point,
    pub current_brush: Brush,
}

impl CtxInfo {
    pub fn new(width: usize, height: usize, stride: usize) -> Self {
        Self {
            width,
            height,
            stride,
            current_pos: Point::default(),
            current_brush: Brush::default(),
        }
    }

    pub fn new_from_gop(info: &ModeInfo) -> Self {
        Self::new(info.resolution().0, info.resolution().1, info.stride())
    }
}

#[inline]
fn calc_alpha(color: i32, dest: i32, alpha: i32) -> u8 {
    const HALF: i32 = 1 << (u8::BITS - 1);
    let v = color * alpha + dest * (u8::MAX as i32 - alpha);
    let s = v + HALF;
    ((s + (s >> u8::BITS)) >> u8::BITS) as u8
}

#[inline]
fn get_glyph_by_index(bmp: &Bmp8, index: usize) -> (usize, usize, usize, usize) {
    let cell_width = bmp.width() / puzzle_core::BOARD_WIDTH;
    let cell_height = bmp.height() / puzzle_core::BOARD_HEIGHT;

    let i = index - 1;
    let cx = i % puzzle_core::BOARD_WIDTH;
    let cy = i / puzzle_core::BOARD_WIDTH;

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
        self.info().stride
    }

    fn raw_buffer(&self) -> &[u8];
    fn raw_buffer_mut(&mut self) -> &mut [u8];

    fn calc_pixel_index(&self, x: usize, y: usize) -> usize {
        y * self.width() + x
    }
    fn calc_bytes_index(&self, x: usize, y: usize) -> usize {
        self.calc_pixel_index(x, y) * self.bytes_per_pixel()
    }

    fn get_pixel_by_bytes_index(&self, index: usize) -> RGB8 {
        let color = unsafe { *(self.raw_buffer().as_ptr().add(index)) as *const u32 } as u32;
        T::from_u32(color)
    }

    fn set_pixel_by_bytes_index(&mut self, index: usize, color: RGB8) {
        let pixel = T::to_u32(color);
        unsafe {
            *(self.raw_buffer_mut().as_mut_ptr().add(index) as *mut u32) = pixel;
        }
    }

    fn clear(&mut self, color: RGB8) {
        let (_, pixels, _) = unsafe { self.raw_buffer_mut().align_to_mut::<u32>() }; // &[u8] -> &[u32]
        pixels.fill(T::to_u32(color)); // memset() / FillMemory() 相当
    }

    fn get_pixel(&self, x: usize, y: usize) -> RGB8 {
        self.get_pixel_by_bytes_index(self.calc_bytes_index(x, y))
    }

    fn set_pixel(&mut self, x: usize, y: usize, color: RGB8) {
        self.set_pixel_by_bytes_index(self.calc_bytes_index(x, y), color);
    }

    fn current_pos(&self) -> &Point {
        &self.info().current_pos
    }
    fn current_pos_mut(&mut self) -> &mut Point {
        &mut self.info_mut().current_pos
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

    fn move_to(&mut self, x: usize, y: usize) -> Point {
        mem::replace(&mut self.current_pos_mut(), Point { x, y })
    }

    fn draw_rectangle(&mut self, x: usize, y: usize, width: usize, height: usize) {
        let brush = self.current_brush();
        if let Some(brush_color) = brush.get_color() {
            for j in y..(y + height) {
                for i in x..(x + width) {
                    self.set_pixel(i, j, brush_color);
                }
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
        src_top_down_bmp: &Bmp8,
        src_x: usize,
        src_y: usize,
        color: RGB8,
    ) {
        for row in 0..height {
            let src_row = src_top_down_bmp.height() - 1 - (src_y + row);
            let dest_row = y + row;

            let src_y_offset = src_row * src_top_down_bmp.row_bytes() + src_x;
            let dest_y_offset = (dest_row * self.width() + x) * self.bytes_per_pixel();

            for col in 0..width {
                let alpha = src_top_down_bmp.raw_buffer()[src_y_offset + col];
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

                    let r = calc_alpha(color.r as i32, dest_rgb.r as i32, alpha as i32);
                    let g = calc_alpha(color.g as i32, dest_rgb.g as i32, alpha as i32);
                    let b = calc_alpha(color.b as i32, dest_rgb.b as i32, alpha as i32);
                    T::to_u32(RGB8::new(r, g, b))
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

pub(crate) struct GopCtx<'a, T: PixelOrder> {
    fb: &'static mut [u8],
    _pixel_order_marker: PhantomData<T>, // T を保持し続ける
    info: CtxInfo,
    gop: &'a mut ScopedProtocol<GraphicsOutput>,
}

impl<'a, T> GopCtx<'a, T>
where
    T: PixelOrder,
{
    pub fn new_from_gop(gop: &'a mut ScopedProtocol<GraphicsOutput>) -> Self {
        let info = gop.current_mode_info();
        let fb = unsafe {
            slice::from_raw_parts_mut(gop.frame_buffer().as_mut_ptr(), gop.frame_buffer().size())
        };

        Self {
            fb,
            _pixel_order_marker: PhantomData,
            info: CtxInfo::new_from_gop(&info),
            gop,
        }
    }

    pub fn gop_mut(&mut self) -> &mut ScopedProtocol<GraphicsOutput> {
        &mut self.gop
    }
}

impl<'a, T> GraphicCtx<T> for GopCtx<'a, T>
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
        &self.fb
    }

    fn raw_buffer_mut(&mut self) -> &mut [u8] {
        &mut self.fb
    }
}

#[derive(Copy, Clone)]
pub(crate) struct TileCtx<T: PixelOrder> {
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
            buffer: unsafe { core::ptr::addr_of_mut!(BOARD_BUFFER[index]) as *mut u8 },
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

struct RenderStuff<'a, T: PixelOrder> {
    game: UefiGame,
    tile_ctx_array: [TileCtx<T>; puzzle_core::TILES],
    gop_ctx: GopCtx<'a, T>,
}

fn render<T: PixelOrder>(stuff: &mut RenderStuff<T>) {
    const TOTAL_TILE_WIDTH: usize = puzzle_core::BOARD_WIDTH * TILE_WIDTH;
    const TOTAL_TILE_HEIGHT: usize = puzzle_core::BOARD_HEIGHT * TILE_HEIGHT;

    let mut ctx = GopCtx::<T>::new_from_gop(stuff.gop_ctx.gop_mut());

    ctx.clear(RGB8::new(42, 53, 53));

    let brush = Brush::new(RGB8::new(82, 102, 102));
    let _ = ctx.select_brush(brush);

    let half_view_width = ctx.width() / 2;
    let half_view_height = ctx.height() / 2;

    let board_offset_x = half_view_width - (TOTAL_TILE_WIDTH + BORDER_WIDTH * 2) / 2;
    let board_offset_y = half_view_height - (TOTAL_TILE_HEIGHT + BORDER_HEIGHT * 2) / 2;

    ctx.draw_rectangle(
        board_offset_x,
        board_offset_y,
        TOTAL_TILE_WIDTH + BORDER_WIDTH * 2,
        TOTAL_TILE_HEIGHT + BORDER_HEIGHT * 2,
    );

    let tile_offset_x = half_view_width - TOTAL_TILE_WIDTH / 2;
    let tile_offset_y = half_view_height - TOTAL_TILE_HEIGHT / 2;

    for row in 0..puzzle_core::BOARD_HEIGHT {
        for col in 0..puzzle_core::BOARD_WIDTH {
            let index = row * puzzle_core::BOARD_WIDTH + col;
            let tile_ctx = &stuff.tile_ctx_array[index];

            let tile_x = tile_offset_x + col * TILE_WIDTH;
            let tile_y = tile_offset_y + row * TILE_HEIGHT;

            ctx.bitblt(tile_x, tile_y, TILE_WIDTH, TILE_HEIGHT, tile_ctx, 0, 0);
        }
    }
}

fn init_tiles<T: PixelOrder>(bmp: &Bmp8) -> [TileCtx<T>; puzzle_core::TILES] {
    let mut array = [const { None }; puzzle_core::TILES];

    for i in 0..puzzle_core::TILES {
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
    let _ = uefi::helpers::init();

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
    // game.shuffle();

    let digit = 12;

    // uefi::println!("Drawing digit {}", digit);

    let bmp = Bmp8::parse_bmp8(DIGITS_BMP8).expect("bmp8 parse failed");

    // 画面情報
    let info = gop.current_mode_info();
    match info.pixel_format() {
        PixelFormat::Rgb => {
            type P = RgbOrder;
            let mut a = RenderStuff {
                game,
                tile_ctx_array: init_tiles::<P>(&bmp),
                gop_ctx: GopCtx::new_from_gop(&mut gop),
            };
            render::<P>(&mut a);
        }
        PixelFormat::Bgr => {
            type P = BgrOrder;
            let mut a = RenderStuff {
                game,
                tile_ctx_array: init_tiles::<P>(&bmp),
                gop_ctx: GopCtx::new_from_gop(&mut gop),
            };
            render::<P>(&mut a);
        }
        _ => panic!("Unsupported pixel format"),
    }

    Status::SUCCESS
}

struct Bmp8<'a> {
    width: usize,
    height: usize,
    row_bytes: usize, // 4バイト境界パディング込み
    data: &'a [u8],   // 画素インデックス
}

impl<'a> Bmp8<'a> {
    #[inline]
    pub fn width(&self) -> usize {
        self.width
    }

    #[inline]
    pub fn height(&self) -> usize {
        self.height
    }

    #[inline]
    pub fn row_bytes(&self) -> usize {
        self.row_bytes
    }

    #[inline]
    pub fn raw_buffer(&self) -> &[u8] {
        self.data
    }

    #[inline]
    fn rd_u16(b: &[u8], o: usize) -> u16 {
        u16::from_le_bytes([b[o], b[o + 1]])
    }
    #[inline]
    fn rd_u32(b: &[u8], o: usize) -> u32 {
        u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
    }
    #[inline]
    fn rd_i32(b: &[u8], o: usize) -> i32 {
        i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
    }

    pub fn parse_bmp8(data: &'a [u8]) -> Option<Self> {
        // "BM" (Windows形式) を前提とする。詳細は BITMAPFILEHEADER 構造体を参照
        const BITMAP_FILE_HEADER_BF_OFF_BITS: usize = 2 + 4 + 2 + 2; // 10
        const BITMAP_FILE_HEADER_SIZE: usize =
            BITMAP_FILE_HEADER_BF_OFF_BITS + u32::BITS.div_ceil(8) as usize; // 14
        // Windows DIB ヘッダは BITMAPINFOHEADER（40）を前提とする
        const BITMAP_INFO_HEADER_SIZE: usize = 40;

        let pixel_offset = Self::rd_u32(data, BITMAP_FILE_HEADER_BF_OFF_BITS) as usize;

        let width = Self::rd_i32(data, 18);
        let height = Self::rd_i32(data, 22); // <0 で top-down
        let planes = Self::rd_u16(data, 26);
        let bpp = Self::rd_u16(data, 28);
        let comp = Self::rd_u32(data, 30);

        if planes != 1 || bpp != 8 || comp != 0 {
            return None;
        }

        let row_bytes = (width + 3) & !3; // 1B/px を 4B 境界に

        // パレットは DIB の直後に 256×4B（BGRA）
        let pal_off = BITMAP_FILE_HEADER_SIZE + BITMAP_INFO_HEADER_SIZE;
        let pal_end = pal_off + 256 * 4;
        if pal_end > data.len() || pixel_offset > data.len() {
            return None;
        }
        let need = pixel_offset.checked_add(row_bytes.checked_mul(height)? as usize)?;
        if need > data.len() {
            return None;
        }

        Some(Bmp8 {
            width: width.unsigned_abs() as usize,
            height: height.unsigned_abs() as usize,
            row_bytes: row_bytes as usize,
            data: &data[pixel_offset..need],
        })
    }
}

#[cfg(not(test))]
#[panic_handler]
fn panic_handler(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}
