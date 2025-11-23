#![no_std]
#![no_main]

use core::marker::PhantomData;
use core::ops::Not;
use core::{mem, panic, ptr, slice};
use puzzle_core::Randomize;
use rgb::RGB8;
use rgb::alt::BGR8;
use uefi::boot;
use uefi::boot::ScopedProtocol;
use uefi::prelude::*;
use uefi::proto::console::gop::{GraphicsOutput, ModeInfo, PixelFormat};
use uefi::proto::rng::Rng;

const BASE_WIDTH: usize = 640;
const BASE_HEIGHT: usize = 480;
const BASE_BPP: usize = 4; // UEFI を前提とする

const GLYPH_WIDTH: usize = 128;
const GLYPH_HEIGHT: usize = 128;
const TILE_WIDTH: usize = GLYPH_WIDTH;
const TILE_HEIGHT: usize = GLYPH_HEIGHT;
const TILE_BUFFER_SIZE: usize = TILE_WIDTH * TILE_HEIGHT * BASE_BPP;
const BOARD_BUFFER_SIZE: usize = TILE_BUFFER_SIZE * (puzzle_core::TILES);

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

    fn base_x(&self) -> usize {
        0
    }

    fn base_y(&self) -> usize {
        0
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
        for row in 0..height {
            let src_offset = (src_y + row) * src.stride() + src_x;
            let dest_offset = (y + row) * self.stride() + x;
            let src_slice = &src.raw_buffer()[src_offset..src_offset + width];
            let dest_slice = &mut self.raw_buffer_mut()[dest_offset..dest_offset + width];
            dest_slice.copy_from_slice(src_slice);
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
        todo!("use self.gop.blt()")
    }
}

pub(crate) struct TileCtx<T: PixelOrder> {
    buffer: *mut u8,
    _pixel_order_marker: PhantomData<T>, // T を保持し続ける
    info: CtxInfo,
}

impl<T> TileCtx<T>
where
    T: PixelOrder,
{
    pub fn new_for_index(index: usize) -> Self {
        Self {
            buffer: unsafe { core::ptr::addr_of_mut!(BOARD_BUFFER[index]) as *mut u8 },
            _pixel_order_marker: PhantomData,
            info: CtxInfo::new(TILE_WIDTH, TILE_HEIGHT, TILE_WIDTH),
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

    fn base_x(&self) -> usize {
        0
    }

    fn base_y(&self) -> usize {
        0
    }

    fn raw_buffer(&self) -> &[u8] {
        unsafe { slice::from_raw_parts(self.buffer, TILE_BUFFER_SIZE) }
    }

    fn raw_buffer_mut(&mut self) -> &mut [u8] {
        unsafe { slice::from_raw_parts_mut(self.buffer, TILE_BUFFER_SIZE) }
    }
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
    blit_glyph_bmp8_gray_as_alpha_region_noclip::<GopCtx<T>, T>(
        &mut ctx,
        10,
        20,
        TILE_WIDTH,
        TILE_HEIGHT,
        bmp,
        0,
        0,
        RGB8::new(0, 255, 0),
    );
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

struct Bmp8<'a> {
    width: usize,
    height: usize,
    stride: usize,     // 4バイト境界パディング込み
    palette: &'a [u8], // 256×BGRA
    data: &'a [u8],    // 画素インデックス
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
    pub fn stride(&self) -> usize {
        self.stride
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
            stride: row_bytes as usize,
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
fn blit_glyph_bmp8_gray_as_alpha_region_noclip<Ctx: GraphicCtx<T>, T: PixelOrder>(
    ctx: &mut Ctx,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    src_bmp: Bmp8,
    src_x: usize,
    src_y: usize,
    color: RGB8,
) {
    let dst_bpp = ctx.bytes_per_pixel();
    debug_assert!(dst_bpp == 4); // 32bpp 前提

    let dst_width = ctx.width();
    let dst_buf = ctx.raw_buffer_mut();

    let src_buf = src_bmp.raw_buffer();
    let src_stride = src_bmp.stride();

    // 前景色は論理 RGB のまま使う
    let fg_r = color.r as u32;
    let fg_g = color.g as u32;
    let fg_b = color.b as u32;

    for row in 0..height {
        let src_row = height - 1 - (src_y + row);
        let dst_row = y + row;

        // src: 8bpp
        let src_line_offset = src_row * src_stride + src_x;

        // dst: 32bpp
        let dst_line_offset_bytes = (dst_row * dst_width + x) * dst_bpp;

        for col in 0..width {
            let alpha = src_buf[src_line_offset + col] as u32;

            // 黒 (0) は完全透明
            if alpha == 0 {
                continue;
            }

            let inv_alpha = 255 - alpha;
            let dst_pixel_offset_bytes = dst_line_offset_bytes + col * dst_bpp;

            let dst_ptr = unsafe { dst_buf.as_mut_ptr().add(dst_pixel_offset_bytes) as *mut u32 };

            // dst を PixelOrder 経由で論理 RGB に戻す
            let dst_u32 = unsafe { ptr::read_unaligned(dst_ptr) };
            let dst_rgb = T::from_u32(dst_u32);

            let dr = dst_rgb.r as u32;
            let dg = dst_rgb.g as u32;
            let db = dst_rgb.b as u32;

            // out = (fg * α + dst * (255 - α)) / 255
            let r = (fg_r * alpha + dr * inv_alpha + 127) / 255;
            let g = (fg_g * alpha + dg * inv_alpha + 127) / 255;
            let b = (fg_b * alpha + db * inv_alpha + 127) / 255;

            let out_rgb = RGB8::new(r as u8, g as u8, b as u8);

            // PixelOrder に従って物理フォーマットに変換して書き戻す
            let out_u32 = T::to_u32(out_rgb);
            unsafe {
                ptr::write_unaligned(dst_ptr, out_u32);
            }
        }
    }

    // const ALPHA_MIN: u8 = u8::MIN;
    // const ALPHA_MAX: u8 = u8::MAX;

    // for row in 0..height {
    //     let src_row = src_y + row;
    //     let dest_row = y + row;

    //     let src_row_offset = src_row * src_bmp.stride() + src_x;
    //     let dest_row_offset = dest_row * ctx.stride() + x * ctx.bytes_per_pixel();

    //     for col in 0..width {
    //         let alpha = src_bmp.raw_buffer()[src_row_offset + col];

    //         if alpha <= ALPHA_MIN {
    //             continue;
    //         }

    //         let inverted = !alpha;
    //         let dest_pixel_offset = dest_row_offset + col * ctx.bytes_per_pixel();
    //         let dest_ptr =
    //             unsafe { ctx.raw_buffer_mut().as_mut_ptr().add(dest_pixel_offset) as *mut u32 };

    //         // let dest_u32 = unsafe { ptr::read_unaligned(dest_ptr) };
    //         let dest_u32 = unsafe { *dest_ptr };
    //         let dest_rgb = T::from_u32(dest_u32);

    //         let r = (color.r * alpha + dest_rgb.r * inverted + (ALPHA_MAX >> 1)) / ALPHA_MAX;
    //         let g = (color.g * alpha + dest_rgb.g * inverted + (ALPHA_MAX >> 1)) / ALPHA_MAX;
    //         let b = (color.b * alpha + dest_rgb.b * inverted + (ALPHA_MAX >> 1)) / ALPHA_MAX;
    //         let out = T::to_u32(RGB8::new(r, g, b));
    //         unsafe {
    //             *dest_ptr = out;
    //         }
    //     }
    // }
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
