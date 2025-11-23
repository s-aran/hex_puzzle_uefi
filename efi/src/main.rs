#![no_std]
#![no_main]

use core::marker::PhantomData;
use core::{mem, panic, slice};
use puzzle_core::{Game, Randomize};
use rgb::RGB8;
use rgb::alt::BGR8;
use uefi::boot;
use uefi::boot::ScopedProtocol;
use uefi::prelude::*;
use uefi::proto::console::gop::{GraphicsOutput, PixelFormat};
use uefi::proto::rng::Rng;

const BASE_WIDTH: usize = 640;
const BASE_HEIGHT: usize = 480;

const TILE_WIDTH: usize = 128;
const TILE_HEIGHT: usize = 128;

// ピースに表示する文字の画像 (8bppグレースケール)
static DIGITS_BMP8: &[u8] = include_bytes!("../../assets/pieces.bmp");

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

#[derive(Default)]
pub(crate) struct Point {
    x: usize,
    y: usize,
}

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

trait GraphicCtx<T>
where
    T: PixelOrder,
{
    fn width(&self) -> usize;
    fn height(&self) -> usize;

    fn bytes_per_pixel(&self) -> usize;
    fn stride(&self) -> usize;

    fn raw_buffer(&self) -> &[u8];
    fn raw_buffer_mut(&mut self) -> &mut [u8];

    fn calc_pixel_index(&self, x: usize, y: usize) -> usize {
        y * self.width() + x
    }
    fn calc_bytes_index(&self, x: usize, y: usize) -> usize {
        self.calc_pixel_index(x, y) * self.bytes_per_pixel()
    }

    fn get_pixel_by_bytes_index(&self, index: usize) -> RGB8;
    fn set_pixel_by_bytes_index(&mut self, index: usize, color: RGB8);

    fn get_pixel(&self, x: usize, y: usize) -> RGB8 {
        self.get_pixel_by_bytes_index(self.calc_bytes_index(x, y))
    }

    fn set_pixel(&mut self, x: usize, y: usize, color: RGB8) {
        self.set_pixel_by_bytes_index(self.calc_bytes_index(x, y), color);
    }

    fn clear(&mut self, color: RGB8);

    fn current_pos(&self) -> &Point;
    fn current_pos_mut(&mut self) -> &mut Point;

    fn current_brush(&self) -> &Brush;
    fn current_brush_mut(&mut self) -> &mut Brush;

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

    fn bitblt<Ctx>(
        &mut self,
        x: usize,
        y: usize,
        width: usize,
        height: usize,
        src: &Ctx,
        src_x: usize,
        src_y: usize,
    ) where
        Ctx: GraphicCtx<T>,
    {
        for row in 0..height {
            let src_offset = (src_y + row) * src.stride() + src_x;
            let dest_offset = (y + row) * self.stride() + x;
            let src_slice = &src.raw_buffer()[src_offset..src_offset + width];
            let dest_slice = &mut self.raw_buffer_mut()[dest_offset..dest_offset + width];
            dest_slice.copy_from_slice(src_slice);
        }
    }
}

pub(crate) struct GopCtx<T>
where
    T: PixelOrder,
{
    fb: &'static mut [u8],
    width: usize,
    height: usize,
    stride: usize,
    _pixel_order_marker: PhantomData<T>, // T を保持し続ける

    current_pos: Point,
    current_brush: Brush,
}

impl<T> GopCtx<T>
where
    T: PixelOrder,
{
    pub fn new_from_gop(gop: &mut ScopedProtocol<GraphicsOutput>) -> Self {
        let info = gop.current_mode_info();
        let stride = info.stride() as usize;
        let fb = unsafe {
            slice::from_raw_parts_mut(gop.frame_buffer().as_mut_ptr(), gop.frame_buffer().size())
        };

        Self {
            fb,
            width: info.resolution().0,
            height: info.resolution().1,
            stride,
            _pixel_order_marker: PhantomData,
            current_pos: Point::default(),
            current_brush: Brush::default(),
        }
    }
}

impl<T> GraphicCtx<T> for GopCtx<T>
where
    T: PixelOrder,
{
    #[inline]
    fn width(&self) -> usize {
        self.width
    }

    #[inline]
    fn height(&self) -> usize {
        self.height
    }

    #[inline]
    fn bytes_per_pixel(&self) -> usize {
        4
    }

    #[inline]
    fn stride(&self) -> usize {
        self.stride
    }

    #[inline]
    fn raw_buffer(&self) -> &[u8] {
        &self.fb
    }

    #[inline]
    fn raw_buffer_mut(&mut self) -> &mut [u8] {
        &mut self.fb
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

    fn current_pos(&self) -> &Point {
        &self.current_pos
    }

    fn current_pos_mut(&mut self) -> &mut Point {
        &mut self.current_pos
    }

    fn current_brush(&self) -> &Brush {
        &self.current_brush
    }

    fn current_brush_mut(&mut self) -> &mut Brush {
        &mut self.current_brush
    }
}

struct BufferCtx<T>
where
    T: PixelOrder,
{
    buffer: [u8; BASE_WIDTH * BASE_HEIGHT * GopCtx::by],
    width: usize,
    height: usize,
    stride: usize,
    _pixel_order_marker: PhantomData<T>, // T を保持し続ける

    current_pos: Point,
    current_brush: Brush,
}

impl<T> GraphicCtx<T> for BufferCtx<T>
where
    T: PixelOrder,
{
    #[inline]
    fn width(&self) -> usize {
        self.width
    }

    #[inline]
    fn height(&self) -> usize {
        self.height
    }

    #[inline]
    fn bytes_per_pixel(&self) -> usize {
        3
    }

    #[inline]
    fn stride(&self) -> usize {
        self.width() * self.bytes_per_pixel()
    }

    #[inline]
    fn raw_buffer(&self) -> &[u8] {
        &self.buffer
    }

    #[inline]
    fn raw_buffer_mut(&mut self) -> &mut [u8] {
        &mut self.buffer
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
        // 24bpp
    }

    fn current_pos(&self) -> &Point {
        todo!()
    }

    fn current_pos_mut(&mut self) -> &mut Point {
        todo!()
    }

    fn current_brush(&self) -> &Brush {
        todo!()
    }

    fn current_brush_mut(&mut self) -> &mut Brush {
        todo!()
    }
    //
}

fn render<T: PixelOrder>(gop: &mut ScopedProtocol<GraphicsOutput>) {
    let mut ctx = GopCtx::<T>::new_from_gop(gop);
    ctx.clear(RGB8::default());

    let brush = Brush::new(RGB8::new(42, 53, 53));
    let _ = ctx.select_brush(brush);
    ctx.draw_rectangle(100, 200, 300, 400);
    // ctx.draw_rectangle(0, 0, ctx.width(), ctx.height());

    let brush = Brush::new(RGB8::new(162, 204, 204));
    let _ = ctx.select_brush(brush);
    // let _ = ctx.move_to(tile_x, tile_y);
    // ctx.draw_rectangle(tile_w, tile_h);

    // タイル塗り
    // fill_rect(
    //     &mut fb, stride, bgr_order, tile_x, tile_y, tile_w, tile_h, 162, 204, 204,
    // );

    // スプライト読み込み（8bppグレーBMP）
    let bmp = Bmp8::parse_bmp8(DIGITS_BMP8).expect("bmp8 parse failed");

    // 例：数字「12」を取り出す（1..=16）
    // let (sx, sy, sw_cell, sh_cell) = sprite_cell_4x4(bmp.w, bmp.h, digit);

    // 196x196 のタイル中央に 193x193 のセルを置くので 1～2px 余る → 中央寄せ
    // let gx = tile_x + (tile_w - sw_cell) / 2;
    // let gy = tile_y + (tile_h - sh_cell) / 2;

    // 合成（黒背景・白文字素材なら invert_gray=false）
    // blit_glyph_bmp8_gray_as_alpha_region_noclip(
    //     &mut ctx.fb,
    //     stride,
    //     bgr_order,
    //     gx,
    //     gy,
    //     bmp,
    //     sx,
    //     sy,
    //     sw_cell,
    //     sh_cell,
    //     255,
    //     255,
    //     255, // 前景色（文字色）
    //     8,
    //     255,   // αしきい値（薄ノイズを切るなら 8 が目安）
    //     false, // 黒背景・白文字 → false
    // );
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

    // let mut game = match Game::<UefiRandom>::new() {
    //     Ok(r) => r,
    //     Err(s) => return s.status(),
    // };

    // game.shuffle();

    let digit = 12;

    // uefi::println!("Drawing digit {}", digit);

    // 画面情報
    let info = gop.current_mode_info();
    let (screen_width, screen_height) = info.resolution();
    let stride = info.stride() as usize;
    let bgr_order = matches!(info.pixel_format(), PixelFormat::Bgr);

    // タイル領域（例）
    let tile_x = 0usize;
    let tile_y = 0usize;
    let tile_w = 128usize;
    let tile_h = 128usize;

    match info.pixel_format() {
        PixelFormat::Rgb => render::<RgbOrder>(&mut gop),
        PixelFormat::Bgr => render::<BgrOrder>(&mut gop),
        _ => panic!("Unsupported pixel format"),
    }

    Status::SUCCESS
}

#[derive(Copy, Clone)]
struct Bmp8<'a> {
    w: usize,
    h: usize,
    top_down: bool,
    row_bytes: usize,  // 4バイト境界パディング込み
    palette: &'a [u8], // 256×BGRA
    data: &'a [u8],    // 画素インデックス
}

impl<'a> Bmp8<'a> {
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

        let top_down = height < 0;
        let (w, h) = (
            width.unsigned_abs() as usize,
            height.unsigned_abs() as usize,
        );
        let row_bytes = (w + 3) & !3; // 1B/px を 4B 境界に

        // パレットは DIB の直後に 256×4B（BGRA）
        let pal_off = BITMAP_FILE_HEADER_SIZE + BITMAP_INFO_HEADER_SIZE;
        let pal_end = pal_off + 256 * 4;
        if pal_end > data.len() || pixel_offset > data.len() {
            return None;
        }
        let need = pixel_offset.checked_add(row_bytes.checked_mul(h)?)?;
        if need > data.len() {
            return None;
        }

        Some(Bmp8 {
            w,
            h,
            top_down,
            row_bytes,
            palette: &data[pal_off..pal_end],
            data: &data[pixel_offset..need],
        })
    }
}

/// 8bpp（パレット）BMPの一部分（サブレクト）を、グレー値=αとして前景色でSRC-over合成（ノークリップ高速版）
/// - fb_stride_px: 1行のピクセル数（bytes ではなく pixels）。= info.stride()
/// - bgr_order: PixelFormat::Bgr なら true（OVMFはだいたいtrue）
/// - (src_x,src_y,src_w,src_h): BMP 内の切り出し矩形（トップダウンは内部で面倒見る）
/// - (dst_x,dst_y): 画面上の描画位置（非負）
/// - alpha_min/alpha_max: 端カット（例: 8 / 255）
/// - invert_gray: 白背景・黒文字の素材なら true、黒背景・白文字なら false
#[inline]
fn blit_glyph_bmp8_gray_as_alpha_region_noclip(
    fb: &mut [u8],
    fb_stride_px: usize,
    bgr_order: bool,
    dst_x: usize,
    dst_y: usize,
    bmp: Bmp8<'_>,
    src_x: usize,
    src_y: usize,
    src_w: usize,
    src_h: usize,
    fr: u8,
    fg: u8,
    fbcol: u8,
    alpha_min: u8,
    alpha_max: u8,
    invert_gray: bool,
) {
    let row_bytes = bmp.row_bytes;

    for r in 0..src_h {
        // BMPの上下方向を吸収
        let sy = src_y + r;
        let src_y_idx = if bmp.top_down { sy } else { bmp.h - 1 - sy };
        let srow = src_y_idx * row_bytes;

        let dy = dst_y + r;
        let dst_row = dy * fb_stride_px * 4;

        // 1ライン走査
        for c in 0..src_w {
            let sx = src_x + c;
            let idx = bmp.data[srow + sx] as usize;

            // パレット BGRA -> 輝度（R,G,Bの加重平均）
            let b = bmp.palette[idx * 4 + 0] as u16;
            let g = bmp.palette[idx * 4 + 1] as u16;
            let r = bmp.palette[idx * 4 + 2] as u16;
            let mut a = ((r * 77 + g * 150 + b * 29 + 128) >> 8) as u8;

            if invert_gray {
                a = 255u8.wrapping_sub(a);
            }
            if a <= alpha_min {
                continue;
            }
            if a >= alpha_max {
                // 完全不透明の高速経路
                let di = dst_row + (dst_x + c) * 4;
                if bgr_order {
                    fb[di + 0] = fbcol;
                    fb[di + 1] = fg;
                    fb[di + 2] = fr;
                } else {
                    fb[di + 0] = fr;
                    fb[di + 1] = fg;
                    fb[di + 2] = fbcol;
                }
                fb[di + 3] = 0;
                continue;
            }

            // 半透明：α合成
            let di = dst_row + (dst_x + c) * 4;
            let (dr, dg, db) = if bgr_order {
                (fb[di + 2], fb[di + 1], fb[di + 0])
            } else {
                (fb[di + 0], fb[di + 1], fb[di + 2])
            };

            let a16 = a as u16;
            let ia = 255u16 - a16;
            let or = ((fr as u16 * a16) + (dr as u16 * ia) + 127) / 255;
            let og = ((fg as u16 * a16) + (dg as u16 * ia) + 127) / 255;
            let ob = ((fbcol as u16 * a16) + (db as u16 * ia) + 127) / 255;

            if bgr_order {
                fb[di + 0] = ob as u8;
                fb[di + 1] = og as u8;
                fb[di + 2] = or as u8;
            } else {
                fb[di + 0] = or as u8;
                fb[di + 1] = og as u8;
                fb[di + 2] = ob as u8;
            }
            fb[di + 3] = 0;
        }
    }
}

/// 1..=16 のセル番号を 4x4 グリッドで (src_x,src_y,src_w,src_h) に変換
#[inline]
fn sprite_cell_4x4(bmp_w: usize, bmp_h: usize, index1: usize) -> (usize, usize, usize, usize) {
    // index1: 1..=16（空白を含めるなら16を空に）
    let cols = 4usize;
    let rows = 4usize;
    let cell_w = bmp_w / cols; // 772/4 = 193
    let cell_h = bmp_h / rows;

    let i = index1 - 1;
    let cx = i % cols;
    let cy = i / cols;

    (cx * cell_w, cy * cell_h, cell_w, cell_h)
}

#[cfg(not(test))]
#[panic_handler]
fn panic_handler(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}
