//! The pictures of a surface: shared memory that Slint draws into and the
//! compositor reads.
//!
//! The compositor keeps a frame while it reads it, so there can be up to three
//! per surface. Slint only draws what changed since the last frame. Before it
//! draws into an older one, the areas that changed in the meantime are copied
//! from the last.

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use slint::platform::software_renderer::{PremultipliedRgbaColor, TargetPixel};
use smithay_client_toolkit::shm::raw::RawPool;
use wayland_client::protocol::wl_buffer::WlBuffer;
use wayland_client::protocol::wl_shm::{Format, WlShm};
use wayland_client::{QueueHandle, backend::ObjectId};

use crate::state::{ShmGlobal, State};

/// More would only add delay: the compositor shows one and reads one.
const MAX_FRAMES: usize = 3;
/// Beyond this many areas, one that contains them all is cheaper.
const MAX_RECTS: usize = 8;

/// A pixel as `wl_shm` has it: `0xAARRGGBB`, colours multiplied by alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(transparent)]
pub struct Pixel(u32);

impl TargetPixel for Pixel {
    fn blend(&mut self, color: PremultipliedRgbaColor) {
        let [a, r, g, b] = self.0.to_be_bytes();
        let mut below = PremultipliedRgbaColor {
            red: r,
            green: g,
            blue: b,
            alpha: a,
        };
        TargetPixel::blend(&mut below, color);
        self.0 = u32::from_be_bytes([below.alpha, below.red, below.green, below.blue]);
    }

    fn from_rgb(red: u8, green: u8, blue: u8) -> Self {
        Self(u32::from_be_bytes([0xff, red, green, blue]))
    }

    /// Transparent, where the component draws nothing.
    fn background() -> Self {
        Self(0)
    }
}

/// An area in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Area {
    fn union(self, other: Self) -> Self {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        let right = (self.x + self.width).max(other.x + other.width);
        let bottom = (self.y + self.height).max(other.y + other.height);
        Self {
            x,
            y,
            width: right - x,
            height: bottom - y,
        }
    }
}

/// The areas where a frame is older than the last one drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Stale {
    All,
    Areas(Vec<Area>),
}

impl Stale {
    fn add(&mut self, areas: &[Area]) {
        let Self::Areas(own) = self else { return };
        own.extend_from_slice(areas);
        if own.len() > MAX_RECTS {
            let all = own.drain(..).reduce(Area::union);
            own.extend(all);
        }
    }
}

/// Copies `stale` areas between two pictures that are `width` pixels wide.
fn copy(from: &[Pixel], to: &mut [Pixel], width: usize, stale: &Stale) {
    match stale {
        Stale::All => to.copy_from_slice(from),
        Stale::Areas(areas) => {
            for area in areas {
                for y in area.y..area.y + area.height {
                    let start = y as usize * width + area.x as usize;
                    let row = start..start + area.width as usize;
                    to[row.clone()].copy_from_slice(&from[row]);
                }
            }
        }
    }
}

/// What the compositor's answer about a buffer needs to know.
pub struct BufferData {
    pub surface: ObjectId,
    busy: Arc<AtomicBool>,
}

impl BufferData {
    /// The compositor no longer reads the buffer.
    pub fn release(&self) {
        self.busy.store(false, Ordering::Release);
    }
}

struct Frame {
    pool: RawPool,
    buffer: WlBuffer,
    busy: Arc<AtomicBool>,
    stale: Stale,
}

impl Frame {
    fn new(
        (width, height): (u32, u32),
        surface: &ObjectId,
        shm: &WlShm,
        queue: &QueueHandle<State>,
    ) -> io::Result<Self> {
        let too_large = || io::Error::new(io::ErrorKind::InvalidInput, "the surface is too large");
        let bytes = u64::from(width) * u64::from(height) * 4;
        let bytes = usize::try_from(bytes).map_err(|_| too_large())?;
        let side = |v: u32| i32::try_from(v).map_err(|_| too_large());
        let (width, height) = (side(width)?, side(height)?);
        let stride = width.checked_mul(4).ok_or_else(too_large)?;

        let mut pool = RawPool::new(bytes, &ShmGlobal(shm)).map_err(io::Error::other)?;
        let busy = Arc::new(AtomicBool::new(false));
        let data = BufferData {
            surface: surface.clone(),
            busy: busy.clone(),
        };
        let buffer = pool.create_buffer(0, width, height, stride, Format::Argb8888, data, queue);
        Ok(Self {
            pool,
            buffer,
            busy,
            stale: Stale::All,
        })
    }

    fn pixels(&mut self) -> &mut [Pixel] {
        bytemuck::cast_slice_mut(&mut self.pool.mmap()[..])
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        self.buffer.destroy();
    }
}

/// A frame to draw into. It has the content of the last one, unless `fresh`.
pub struct Canvas<'a> {
    pub pixels: &'a mut [Pixel],
    /// Nothing was drawn yet at this size: draw everything.
    pub fresh: bool,
    index: usize,
}

impl Canvas<'_> {
    pub fn index(&self) -> usize {
        self.index
    }
}

#[derive(Default)]
pub struct Frames {
    size: (u32, u32),
    frames: Vec<Frame>,
    /// The frame drawn last.
    last: Option<usize>,
}

impl Frames {
    /// Frames of another size are of no use.
    pub fn resize(&mut self, size: (u32, u32)) {
        if self.size != size {
            *self = Self {
                size,
                ..Self::default()
            };
        }
    }

    pub fn width(&self) -> usize {
        self.size.0 as usize
    }

    /// The next frame to draw into, or `None` while the compositor has all of
    /// them; it gives one back with `wl_buffer.release`.
    pub fn next(
        &mut self,
        surface: &ObjectId,
        shm: &WlShm,
        queue: &QueueHandle<State>,
    ) -> io::Result<Option<Canvas<'_>>> {
        let free = self
            .frames
            .iter()
            .position(|f| !f.busy.load(Ordering::Acquire));
        let index = match free {
            Some(index) => index,
            None if self.frames.len() < MAX_FRAMES => {
                self.frames
                    .push(Frame::new(self.size, surface, shm, queue)?);
                self.frames.len() - 1
            }
            None => return Ok(None),
        };
        let width = self.width();
        if let Some(last) = self.last.filter(|last| *last != index)
            && let Ok([from, to]) = self.frames.get_disjoint_mut([last, index])
        {
            let stale = std::mem::replace(&mut to.stale, Stale::Areas(Vec::new()));
            copy(from.pixels(), to.pixels(), width, &stale);
        }
        let fresh = self.last.is_none();
        let frame = &mut self.frames[index];
        frame.stale = Stale::Areas(Vec::new());
        Ok(Some(Canvas {
            pixels: frame.pixels(),
            fresh,
            index,
        }))
    }

    /// `areas` of frame `index` were drawn; it is the newest now.
    pub fn drawn(&mut self, index: usize, areas: &[Area]) {
        self.last = Some(index);
        for (i, frame) in self.frames.iter_mut().enumerate() {
            if i != index {
                frame.stale.add(areas);
            }
        }
    }

    /// The buffer of frame `index`, which the compositor gets now.
    pub fn send(&self, index: usize) -> &WlBuffer {
        let frame = &self.frames[index];
        frame.busy.store(true, Ordering::Release);
        &frame.buffer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn color(red: u8, green: u8, blue: u8, alpha: u8) -> PremultipliedRgbaColor {
        PremultipliedRgbaColor {
            red,
            green,
            blue,
            alpha,
        }
    }

    #[test]
    fn pixels_are_premultiplied_argb() {
        assert_eq!(Pixel::from_rgb(1, 2, 3), Pixel(0xff01_0203));
        assert_eq!(Pixel::background(), Pixel(0));
        // Half-covered red on nothing stays half transparent.
        let mut pixel = Pixel::background();
        pixel.blend(color(128, 0, 0, 128));
        assert_eq!(pixel, Pixel(0x8080_0000));
        let mut pixel = Pixel::from_rgb(9, 9, 9);
        pixel.blend(color(10, 20, 30, 255));
        assert_eq!(pixel, Pixel(0xff0a_141e));
    }

    #[test]
    fn copies_only_what_is_stale() {
        let from: Vec<Pixel> = (0..16).map(Pixel).collect();
        let mut to = vec![Pixel(99); 16];
        copy(
            &from,
            &mut to,
            4,
            &Stale::Areas(vec![Area {
                x: 1,
                y: 1,
                width: 2,
                height: 2,
            }]),
        );
        let changed: Vec<usize> = (0..16).filter(|i| to[*i] != Pixel(99)).collect();
        assert_eq!(changed, [5, 6, 9, 10]);
        assert!(changed.iter().all(|i| to[*i] == from[*i]));
        copy(&from, &mut to, 4, &Stale::All);
        assert_eq!(to, from);
    }

    #[test]
    fn many_stale_areas_become_one() {
        let mut stale = Stale::Areas(Vec::new());
        for i in 0..=MAX_RECTS as u32 {
            stale.add(&[Area {
                x: i,
                y: 2 * i,
                width: 1,
                height: 1,
            }]);
        }
        let last = MAX_RECTS as u32;
        let all = Area {
            x: 0,
            y: 0,
            width: last + 1,
            height: 2 * last + 1,
        };
        assert_eq!(stale, Stale::Areas(vec![all]));
        let mut everything = Stale::All;
        everything.add(&[all]);
        assert_eq!(everything, Stale::All);
    }
}
