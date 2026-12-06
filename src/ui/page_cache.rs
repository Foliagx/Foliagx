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
pub const PREVIEW_SCALE: f32 = 0.4;
pub const THUMB_PREVIEW_SCALE: f32 = 0.12;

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

    pub fn preview(
        &mut self,
        page: usize,
        rotation: usize,
        theme: Theme,
    ) -> Option<Arc<RenderImage>> {
        self.image(ImageKey::new(
            RenderKey::new(page, PREVIEW_SCALE),
            rotation,
            theme,
        ))
    }

    pub fn thumb_preview(
        &mut self,
        page: usize,
        rotation: usize,
        theme: Theme,
    ) -> Option<Arc<RenderImage>> {
        self.image(ImageKey::new(
            RenderKey::new(page, THUMB_PREVIEW_SCALE),
            rotation,
            theme,
        ))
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

/// Page whose top edge sits at `offset` in continuous mode. Missing this
/// mapping is what made the page indicator go stale while scrolling.
pub fn page_at_offset(offset: f32, item_height: f32, count: usize) -> usize {
    if count == 0 {
        return 0;
    }
    let page = (offset.max(0.0) / item_height.max(1.0)).floor() as isize;
    page.clamp(0, count as isize - 1) as usize
}

/// Pages worth rendering around `current`: the page itself plus a radius of
/// neighbours, clamped to the document. Keeping this pure makes the prefetch
/// window testable without a window or a real PDF.
pub fn prefetch_pages(current: usize, count: usize, radius: usize) -> Vec<usize> {
    if count == 0 {
        return Vec::new();
    }
    let current = current.min(count - 1);
    let start = current.saturating_sub(radius);
    let end = (current + radius).min(count - 1);
    (start..=end).collect()
}

pub fn to_render_image(page: &RenderedPage, rotation: usize, theme: Theme) -> Arc<RenderImage> {
    let (width, height, mut bgra) = transform_pixels(page, rotation, theme);
    for pixel in bgra.chunks_exact_mut(4) {
        pixel.swap(0, 2);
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
    let rotation = rotation % 4;
    let rotated = rotation % 2 == 1;
    let (dst_w, dst_h) = if rotated {
        (src_h, src_w)
    } else {
        (src_w, src_h)
    };
    let mut out = vec![0u8; dst_w * dst_h * 4];
    let src = &page.pixels;

    let row_stride = src_w * 4;
    match rotation {
        0 => {
            for y in 0..dst_h {
                let src_row = y * row_stride;
                let dst_row = y * dst_w * 4;
                for x in 0..dst_w {
                    copy_pixel(src, src_row + x * 4, &mut out, dst_row + x * 4);
                }
            }
        }
        2 => {
            for y in 0..dst_h {
                let src_row = (src_h - 1 - y) * row_stride;
                let dst_row = y * dst_w * 4;
                for x in 0..dst_w {
                    copy_pixel(
                        src,
                        src_row + (src_w - 1 - x) * 4,
                        &mut out,
                        dst_row + x * 4,
                    );
                }
            }
        }
        1 => {
            for y in 0..dst_h {
                let dst_row = y * dst_w * 4;
                for x in 0..dst_w {
                    let si = ((src_h - 1 - x) * src_w + y) * 4;
                    copy_pixel(src, si, &mut out, dst_row + x * 4);
                }
            }
        }
        _ => {
            for y in 0..dst_h {
                let dst_row = y * dst_w * 4;
                for x in 0..dst_w {
                    let si = (x * src_w + (src_w - 1 - y)) * 4;
                    copy_pixel(src, si, &mut out, dst_row + x * 4);
                }
            }
        }
    }

    match theme {
        Theme::Light => {}
        Theme::Dark => {
            for pixel in out.chunks_exact_mut(4) {
                pixel[0] = 255 - pixel[0];
                pixel[1] = 255 - pixel[1];
                pixel[2] = 255 - pixel[2];
            }
        }
        Theme::Contrast => {
            for pixel in out.chunks_exact_mut(4) {
                for channel in &mut pixel[..3] {
                    *channel = ((*channel as f32 - 128.0) * 1.45 + 128.0).clamp(0.0, 255.0) as u8;
                }
            }
        }
    }

    (dst_w as u32, dst_h as u32, out)
}

#[inline]
fn copy_pixel(src: &[u8], si: usize, out: &mut [u8], di: usize) {
    if si + 3 >= src.len() {
        return;
    }
    let alpha = src[si + 3];
    if alpha == 255 {
        out[di..di + 4].copy_from_slice(&src[si..si + 4]);
    } else if alpha == 0 {
        out[di] = 0;
        out[di + 1] = 0;
        out[di + 2] = 0;
        out[di + 3] = 0;
    } else {
        let alpha = alpha as u32;
        for channel in 0..3 {
            out[di + channel] = ((src[si + channel] as u32 * 255) / alpha).min(255) as u8;
        }
        out[di + 3] = alpha as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(width: u32, height: u32) -> RenderedPage {
        RenderedPage {
            width,
            height,
            pixels: vec![0; width as usize * height as usize * 4],
        }
    }

    #[test]
    fn render_key_rounds_scale_to_thousandths() {
        assert_eq!(RenderKey::new(3, 1.2344).scale_milli, 1234);
        assert_eq!(RenderKey::new(3, 1.2346).scale_milli, 1235);
        assert!((RenderKey::new(3, 2.0).scale() - 2.0).abs() < f32::EPSILON);
    }

    #[test]
    fn pending_keys_render_once_until_completed() {
        let mut cache = PageCache::new();
        let key = RenderKey::new(0, 1.0);
        assert!(cache.mark_pending(key));
        assert!(!cache.mark_pending(key));
        cache.insert_raw(key, page(2, 2));
        assert!(cache.raw(key).is_some());
        assert!(!cache.mark_pending(key));
    }

    #[test]
    fn raw_pages_are_evicted_least_recently_used() {
        let mut cache = PageCache::new();
        for index in 0..MAX_RAW_PAGES + 4 {
            cache.insert_raw(RenderKey::new(index, 1.0), page(1, 1));
        }
        assert!(cache.raw(RenderKey::new(0, 1.0)).is_none());
        assert!(cache.raw(RenderKey::new(MAX_RAW_PAGES + 3, 1.0)).is_some());
    }

    #[test]
    fn thumbnails_use_their_own_preview_scale() {
        let mut cache = PageCache::new();
        let image = to_render_image(&page(2, 2), 0, Theme::Light);
        cache.insert_image(
            ImageKey::new(RenderKey::new(4, THUMB_PREVIEW_SCALE), 0, Theme::Light),
            image,
        );
        assert!(cache.thumb_preview(4, 0, Theme::Light).is_some());
        assert!(cache.thumb_preview(4, 1, Theme::Light).is_none());
        assert!(
            cache
                .image(ImageKey::new(RenderKey::new(4, 0.25), 0, Theme::Light))
                .is_none()
        );
    }

    #[test]
    fn display_size_honours_rotation() {
        let mut cache = PageCache::new();
        let key = RenderKey::new(0, 1.0);
        cache.insert_raw(key, page(200, 100));
        assert_eq!(cache.display_size(key, 0), (200.0, 100.0));
        assert_eq!(cache.display_size(key, 1), (100.0, 200.0));
        assert_eq!(cache.display_size(RenderKey::new(9, 1.0), 0), (0.0, 0.0));
    }

    #[test]
    fn prefetch_window_clamps_to_document() {
        assert_eq!(prefetch_pages(0, 5, 2), vec![0, 1, 2]);
        assert_eq!(prefetch_pages(4, 5, 2), vec![2, 3, 4]);
        assert_eq!(prefetch_pages(2, 5, 2), vec![0, 1, 2, 3, 4]);
        assert_eq!(prefetch_pages(7, 5, 2), vec![2, 3, 4]);
        assert!(prefetch_pages(0, 0, 2).is_empty());
    }

    #[test]
    fn rotation_and_theme_transform_pixels() {
        let mut source = page(2, 1);
        source.pixels[..4].copy_from_slice(&[10, 20, 30, 255]);
        source.pixels[4..8].copy_from_slice(&[40, 50, 60, 255]);

        let rotated = to_rgba_image(&source, 1);
        assert_eq!(rotated.dimensions(), (1, 2));
        assert_eq!(rotated.get_pixel(0, 0).0, [10, 20, 30, 255]);
        assert_eq!(rotated.get_pixel(0, 1).0, [40, 50, 60, 255]);

        let inverted = to_rgba_image(&source, 0);
        let dark = transform_pixels(&source, 0, Theme::Dark);
        assert_eq!(&dark.2[..4], &[245, 235, 225, 255]);
        assert_eq!(inverted.get_pixel(1, 0).0, [40, 50, 60, 255]);

        let wrapped = transform_pixels(&source, 4, Theme::Light);
        assert_eq!(wrapped.0, 2);
        assert_eq!(wrapped.2[..4], source.pixels[..4]);
    }

    #[test]
    fn page_at_offset_tracks_the_visible_page() {
        assert_eq!(page_at_offset(0.0, 100.0, 5), 0);
        assert_eq!(page_at_offset(99.0, 100.0, 5), 0);
        assert_eq!(page_at_offset(100.0, 100.0, 5), 1);
        assert_eq!(page_at_offset(250.0, 100.0, 5), 2);
        assert_eq!(page_at_offset(10_000.0, 100.0, 5), 4);
        assert_eq!(page_at_offset(-40.0, 100.0, 5), 0);
        assert_eq!(page_at_offset(10.0, 0.0, 3), 2);
        assert_eq!(page_at_offset(10.0, 100.0, 0), 0);
    }
}
