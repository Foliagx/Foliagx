use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Arc,
};

use gpui::RenderImage;
use image::{Frame, ImageBuffer};
use rayon::prelude::*;
use smallvec::SmallVec;
use foliagx::pdf::RenderedPage;

// Memory is deliberately generous: keeping every visited page resident makes
// scrolling instant — a page that has ever been on screen never renders twice.
const MAX_RAW_PAGES: usize = 512;
const MAX_IMAGES: usize = 1024;
const PARALLEL_PIXEL_THRESHOLD: usize = 200_000;
pub const PREVIEW_SCALE: f32 = 0.4;
pub const THUMB_PREVIEW_SCALE: f32 = 0.12;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct RenderKey {
    pub page: usize,
    pub scale_milli: u32,
    /// Fallback font family identity. Pages with non-embedded fonts render
    /// different glyphs after the setting changes, so the font must be part
    /// of the key or the cache would keep serving the old glyphs.
    pub font: u16,
}

impl RenderKey {
    pub fn new(page: usize, scale: f32) -> Self {
        Self {
            page,
            scale_milli: (scale.clamp(0.01, 100.0) * 1000.0).round() as u32,
            font: 0,
        }
    }

    pub fn with_font(mut self, font: u16) -> Self {
        self.font = font;
        self
    }

    pub fn scale(self) -> f32 {
        self.scale_milli as f32 / 1000.0
    }
}

/// Stable identity for a fallback font family, from the settings id.
/// `system`/empty mean "no bundled fallback" and share key 0.
pub fn font_key(family: &str) -> u16 {
    match family {
        "" | "system" => 0,
        _ => {
            let mut hash: u32 = 0x811c_9dc5;
            for byte in family.as_bytes() {
                hash ^= u32::from(*byte);
                hash = hash.wrapping_mul(0x0100_0193);
            }
            (hash & 0xffff) as u16
        }
    }
}

/// Monotonic marker bumped when the document changes. Renders capture the
/// value they started with and only publish results while it is unchanged.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RenderEpoch(u64);

impl RenderEpoch {
    pub fn bump(self) -> Self {
        Self(self.0.wrapping_add(1))
    }

    pub fn matches(self, other: Self) -> bool {
        self == other
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ImageKey {
    pub render: RenderKey,
    pub rotation: usize,
    /// PDF content filter, quantized to thousandths (0 = original colors,
    /// 1000 = fully inverted). UI theme is deliberately not part of the key.
    pub filter: u16,
}

impl ImageKey {
    pub fn new(render: RenderKey, rotation: usize, filter: u16) -> Self {
        Self {
            render,
            rotation: rotation % 4,
            filter,
        }
    }
}

/// Quantize a continuous 0.0-1.0 filter value into a cache key fraction.
pub fn filter_key(value: f32) -> u16 {
    (value.clamp(0.0, 1.0) * 1000.0).round() as u16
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
        filter: u16,
        font: u16,
    ) -> Option<Arc<RenderImage>> {
        self.image(ImageKey::new(
            RenderKey::new(page, PREVIEW_SCALE).with_font(font),
            rotation,
            filter,
        ))
    }

    pub fn thumb_preview(
        &mut self,
        page: usize,
        rotation: usize,
        filter: u16,
        font: u16,
    ) -> Option<Arc<RenderImage>> {
        self.image(ImageKey::new(
            RenderKey::new(page, THUMB_PREVIEW_SCALE).with_font(font),
            rotation,
            filter,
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

pub fn to_render_image(page: &RenderedPage, rotation: usize, filter: u16) -> Arc<RenderImage> {
    let (width, height, bgra) = transform_pixels_inner(page, rotation, filter, true);
    let buffer = ImageBuffer::<image::Rgba<u8>, Vec<u8>>::from_raw(width, height, bgra)
        .expect("transformed pixel buffer has a valid size");
    Arc::new(RenderImage::new(SmallVec::from_elem(Frame::new(buffer), 1)))
}

pub fn to_rgba_image(
    page: &RenderedPage,
    rotation: usize,
) -> ImageBuffer<image::Rgba<u8>, Vec<u8>> {
    let (width, height, pixels) = transform_pixels_inner(page, rotation, 0, false);
    ImageBuffer::<image::Rgba<u8>, Vec<u8>>::from_raw(width, height, pixels)
        .expect("transformed pixel buffer has a valid size")
}

#[cfg(test)]
fn transform_pixels(page: &RenderedPage, rotation: usize, filter: u16) -> (u32, u32, Vec<u8>) {
    transform_pixels_inner(page, rotation, filter, false)
}

fn transform_pixels_inner(
    page: &RenderedPage,
    rotation: usize,
    filter: u16,
    bgra_for_gpu: bool,
) -> (u32, u32, Vec<u8>) {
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
    let row_len = dst_w * 4;
    let transform = PixelTransform {
        src_w,
        src_h,
        rotation,
        filter_t: if filter > 0 {
            filter as f32 / 1000.0
        } else {
            0.0
        },
        bgra_for_gpu,
    };

    if row_len > 0 && dst_w * dst_h >= PARALLEL_PIXEL_THRESHOLD {
        out.par_chunks_mut(row_len)
            .enumerate()
            .for_each(|(y, row)| fill_row(src, row, y, transform));
    } else {
        for (y, row) in out.chunks_exact_mut(row_len.max(1)).enumerate() {
            fill_row(src, row, y, transform);
        }
    }

    (dst_w as u32, dst_h as u32, out)
}

#[derive(Clone, Copy)]
struct PixelTransform {
    src_w: usize,
    src_h: usize,
    rotation: usize,
    filter_t: f32,
    bgra_for_gpu: bool,
}

fn fill_row(src: &[u8], row: &mut [u8], y: usize, transform: PixelTransform) {
    let PixelTransform {
        src_w,
        src_h,
        rotation,
        filter_t,
        bgra_for_gpu,
    } = transform;
    let dst_w = row.len() / 4;
    let row_stride = src_w * 4;
    match rotation {
        0 => {
            let src_row = y * row_stride;
            for x in 0..dst_w {
                copy_pixel(src, src_row + x * 4, row, x * 4, filter_t, bgra_for_gpu);
            }
        }
        2 => {
            let src_row = (src_h - 1 - y) * row_stride;
            for x in 0..dst_w {
                copy_pixel(
                    src,
                    src_row + (src_w - 1 - x) * 4,
                    row,
                    x * 4,
                    filter_t,
                    bgra_for_gpu,
                );
            }
        }
        1 => {
            for x in 0..dst_w {
                let si = ((src_h - 1 - x) * src_w + y) * 4;
                copy_pixel(src, si, row, x * 4, filter_t, bgra_for_gpu);
            }
        }
        _ => {
            for x in 0..dst_w {
                let si = (x * src_w + (src_w - 1 - y)) * 4;
                copy_pixel(src, si, row, x * 4, filter_t, bgra_for_gpu);
            }
        }
    }
}

#[inline]
fn copy_pixel(src: &[u8], si: usize, out: &mut [u8], di: usize, filter_t: f32, bgra_for_gpu: bool) {
    if si + 3 >= src.len() {
        return;
    }
    let alpha = src[si + 3];
    let mut rgb = [0u8; 3];
    if alpha == 255 {
        rgb.copy_from_slice(&src[si..si + 3]);
    } else if alpha != 0 {
        let alpha = alpha as u32;
        for channel in 0..3 {
            rgb[channel] = ((src[si + channel] as u32 * 255) / alpha).min(255) as u8;
        }
    }
    if bgra_for_gpu {
        rgb.swap(0, 2);
    }
    if filter_t > 0.0 {
        for channel in &mut rgb {
            let inverted = 255 - *channel;
            *channel =
                (*channel as f32 + (inverted as f32 - *channel as f32) * filter_t).round() as u8;
        }
    }
    out[di..di + 3].copy_from_slice(&rgb);
    out[di + 3] = alpha;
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
    fn render_key_includes_the_font_family() {
        let sans = RenderKey::new(3, 1.0).with_font(font_key("plex-sans"));
        let serif = RenderKey::new(3, 1.0).with_font(font_key("plex-serif"));
        assert_ne!(sans, serif);
        assert_eq!(
            sans,
            RenderKey::new(3, 1.0).with_font(font_key("plex-sans"))
        );
        assert_eq!(font_key("system"), font_key(""));
        assert_ne!(font_key("plex-sans"), font_key("jetbrains-mono"));
    }

    #[test]
    fn stale_render_epochs_do_not_match_after_a_document_switch() {
        let epoch = RenderEpoch::default();
        assert!(epoch.matches(RenderEpoch::default()));
        let next = epoch.bump();
        assert!(!epoch.matches(next));
        assert!(!next.matches(next.bump()));
        assert!(next.matches(next));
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
        let image = to_render_image(&page(2, 2), 0, 0);
        cache.insert_image(
            ImageKey::new(RenderKey::new(4, THUMB_PREVIEW_SCALE), 0, 0),
            image,
        );
        assert!(cache.thumb_preview(4, 0, 0, 0).is_some());
        assert!(cache.thumb_preview(4, 1, 0, 0).is_none());
        assert!(
            cache
                .thumb_preview(4, 0, 0, font_key("plex-sans"))
                .is_none()
        );
        assert!(
            cache
                .image(ImageKey::new(RenderKey::new(4, 0.25), 0, 0))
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
    fn rotation_and_filter_transform_pixels() {
        let mut source = page(2, 1);
        source.pixels[..4].copy_from_slice(&[10, 20, 30, 255]);
        source.pixels[4..8].copy_from_slice(&[40, 50, 60, 255]);

        let rotated = to_rgba_image(&source, 1);
        assert_eq!(rotated.dimensions(), (1, 2));
        assert_eq!(rotated.get_pixel(0, 0).0, [10, 20, 30, 255]);
        assert_eq!(rotated.get_pixel(0, 1).0, [40, 50, 60, 255]);

        let inverted = to_rgba_image(&source, 0);
        let full = transform_pixels(&source, 0, 1000);
        assert_eq!(&full.2[..4], &[245, 235, 225, 255]);
        assert_eq!(inverted.get_pixel(1, 0).0, [40, 50, 60, 255]);

        // filter_key quantizes the continuous value; 50% inverts halfway.
        // Every channel plus its inverse sums to 255, so the midpoint of
        // 10/20/30 is 127.5 -> 128 for all three.
        assert_eq!(filter_key(0.0), 0);
        assert_eq!(filter_key(1.0), 1000);
        assert_eq!(filter_key(1.5), 1000);
        let half = transform_pixels(&source, 0, 500);
        assert_eq!(&half.2[..4], &[128, 128, 128, 255]);

        let wrapped = transform_pixels(&source, 4, 0);
        assert_eq!(wrapped.0, 2);
        assert_eq!(wrapped.2[..4], source.pixels[..4]);
    }

    #[test]
    fn render_image_uses_bgra_and_applies_the_filter_once() {
        let mut source = page(2, 1);
        source.pixels[..4].copy_from_slice(&[10, 20, 30, 255]);
        source.pixels[4..8].copy_from_slice(&[40, 50, 60, 128]);

        let image = to_render_image(&source, 0, 500);
        let bytes = image.as_bytes(0).expect("render image frame");
        let expected = transform_pixels(&source, 0, 500).2;
        for (pixel, source) in bytes.chunks_exact(4).zip(expected.chunks_exact(4)) {
            assert_eq!(pixel, &[source[2], source[1], source[0], source[3]]);
        }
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
