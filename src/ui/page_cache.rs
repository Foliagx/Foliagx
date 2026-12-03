use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Arc,
};

use gpui::RenderImage;
use image::{Frame, ImageBuffer};
use smallvec::SmallVec;
use swiftleaf::pdf::RenderedPage;

use crate::theme::Theme;

const MAX_RAW_PAGES: usize = 32;
const MAX_IMAGES: usize = 48;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct RenderKey {
    pub page: usize,
    pub scale_milli: u32,
}

impl RenderKey {
    pub fn new(page: usize, scale: f32) -> Self {
        Self {
            page,
            scale_milli: (scale.clamp(0.01, 100.0) * 1000.0).round() as u32,
        }
    }

    pub fn scale(self) -> f32 {
        self.scale_milli as f32 / 1000.0
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ImageKey {
    pub render: RenderKey,
    pub rotation: usize,
    pub theme: Theme,
}

impl ImageKey {
    pub fn new(render: RenderKey, rotation: usize, theme: Theme) -> Self {
        Self {
            render,
            rotation: rotation % 4,
            theme,
        }
    }
}

#[derive(Default)]
pub struct PageCache {
    raw: HashMap<RenderKey, Arc<RenderedPage>>,
    raw_lru: VecDeque<RenderKey>,
    images: HashMap<ImageKey, Arc<RenderImage>>,
    image_lru: VecDeque<ImageKey>,
    pending: HashSet<RenderKey>,
}

impl PageCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.raw.clear();
        self.raw_lru.clear();
        self.images.clear();
        self.image_lru.clear();
        self.pending.clear();
    }

    pub fn raw(&self, key: RenderKey) -> Option<Arc<RenderedPage>> {
        self.raw.get(&key).cloned()
    }

    pub fn insert_raw(&mut self, key: RenderKey, page: RenderedPage) {
        self.pending.remove(&key);
        self.raw.insert(key, Arc::new(page));
        self.raw_lru.retain(|existing| existing != &key);
        self.raw_lru.push_back(key);
        while self.raw_lru.len() > MAX_RAW_PAGES {
            if let Some(old) = self.raw_lru.pop_front() {
                self.raw.remove(&old);
            }
        }
    }

    pub fn image(&mut self, key: ImageKey) -> Option<Arc<RenderImage>> {
        let image = self.images.get(&key).cloned();
        if image.is_some() {
            self.image_lru.retain(|existing| existing != &key);
            self.image_lru.push_back(key);
        }
        image
    }

    pub fn insert_image(&mut self, key: ImageKey, image: Arc<RenderImage>) {
        self.images.insert(key, image);
        self.image_lru.retain(|existing| existing != &key);
        self.image_lru.push_back(key);
        while self.image_lru.len() > MAX_IMAGES {
            if let Some(old) = self.image_lru.pop_front() {
                self.images.remove(&old);
            }
        }
    }

    pub fn mark_pending(&mut self, key: RenderKey) -> bool {
        if self.raw.contains_key(&key) || self.pending.contains(&key) {
            return false;
        }
        self.pending.insert(key);
        true
    }

    pub fn unmark_pending(&mut self, key: RenderKey) {
        self.pending.remove(&key);
    }

    pub fn display_size(&self, key: RenderKey, rotation: usize) -> (f32, f32) {
        let Some(page) = self.raw.get(&key) else {
            return (0.0, 0.0);
        };
        let (w, h) = (page.width as f32, page.height as f32);
        if rotation.is_multiple_of(2) {
            (w, h)
        } else {
            (h, w)
        }
    }
}

pub fn to_render_image(page: &RenderedPage, rotation: usize, theme: Theme) -> Arc<RenderImage> {
    let (width, height, pixels) = transform_pixels(page, rotation, theme);
    let mut bgra = Vec::with_capacity(pixels.len());
    for pixel in pixels.chunks_exact(4) {
        bgra.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
    }
    let buffer = ImageBuffer::<image::Rgba<u8>, Vec<u8>>::from_raw(width, height, bgra)
        .expect("transformed pixel buffer has a valid size");
    Arc::new(RenderImage::new(SmallVec::from_elem(Frame::new(buffer), 1)))
}

pub fn to_rgba_image(
    page: &RenderedPage,
    rotation: usize,
) -> ImageBuffer<image::Rgba<u8>, Vec<u8>> {
    let (width, height, pixels) = transform_pixels(page, rotation, Theme::Light);
    ImageBuffer::<image::Rgba<u8>, Vec<u8>>::from_raw(width, height, pixels)
        .expect("transformed pixel buffer has a valid size")
}

fn transform_pixels(page: &RenderedPage, rotation: usize, theme: Theme) -> (u32, u32, Vec<u8>) {
    let src_w = page.width as usize;
    let src_h = page.height as usize;
    let rotated = rotation % 2 == 1;
    let (dst_w, dst_h) = if rotated {
        (src_h, src_w)
    } else {
        (src_w, src_h)
    };
    let mut out = vec![0u8; dst_w * dst_h * 4];
    let src = &page.pixels;

    for y in 0..dst_h {
        for x in 0..dst_w {
            let (sx, sy) = match rotation % 4 {
                1 => (y, src_h - 1 - x),
                2 => (src_w - 1 - x, src_h - 1 - y),
                3 => (src_w - 1 - y, x),
                _ => (x, y),
            };
            let si = (sy * src_w + sx) * 4;
            if si + 3 >= src.len() {
                continue;
            }
            let alpha = src[si + 3];
            let mut straight = [0u8; 3];
            for channel in 0..3 {
                straight[channel] = if alpha == 0 {
                    0
                } else {
                    ((src[si + channel] as u32 * 255) / alpha as u32).min(255) as u8
                };
            }
            let mut rgb = straight;
            match theme {
                Theme::Dark => {
                    for channel in &mut rgb {
                        *channel = 255 - *channel;
                    }
                }
                Theme::Sepia => {
                    let (r, g, b) = (straight[0] as f32, straight[1] as f32, straight[2] as f32);
                    rgb[0] = (0.393 * r + 0.769 * g + 0.189 * b).min(255.0) as u8;
                    rgb[1] = (0.349 * r + 0.686 * g + 0.168 * b).min(255.0) as u8;
                    rgb[2] = (0.272 * r + 0.534 * g + 0.131 * b).min(255.0) as u8;
                }
                Theme::Contrast => {
                    for channel in &mut rgb {
                        *channel =
                            ((*channel as f32 - 128.0) * 1.45 + 128.0).clamp(0.0, 255.0) as u8;
                    }
                }
                Theme::Light => {}
            }
            let di = (y * dst_w + x) * 4;
            out[di] = rgb[0];
            out[di + 1] = rgb[1];
            out[di + 2] = rgb[2];
            out[di + 3] = alpha;
        }
    }
    (dst_w as u32, dst_h as u32, out)
}
