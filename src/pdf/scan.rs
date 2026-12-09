use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};

use rayon::prelude::*;

/// Byte-marker search used on whole-document buffers. `windows().any()` is
/// several times slower than memchr on large files, which dominated opening
/// time for hundred-megabyte PDFs.
pub(crate) fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    memchr::memmem::find(haystack, needle).is_some()
}

/// Search for several markers at once, splitting the buffer across the rayon
/// pool and reporting `base..base + span` on `progress` as chunks finish.
/// Overlapping the chunks by the longest needle keeps matches on boundaries.
pub(crate) fn find_needles<const N: usize>(
    haystack: &[u8],
    needles: [&[u8]; N],
    progress: &AtomicU8,
    base: u8,
    span: u8,
) -> [bool; N] {
    const CHUNKS: usize = 16;
    let chunks = if haystack.len() < 4 * 1024 * 1024 {
        1
    } else {
        CHUNKS
    };
    let overlap = needles
        .iter()
        .map(|needle| needle.len().saturating_sub(1))
        .max()
        .unwrap_or(0);
    let step = haystack.len().div_ceil(chunks).max(1);
    let finished = AtomicUsize::new(0);
    let mut results = [false; N];
    let chunk_results: Vec<[bool; N]> = (0..chunks)
        .into_par_iter()
        .map(|chunk| {
            let start = chunk * step;
            let end = (start + step + overlap).min(haystack.len());
            let mut found = [false; N];
            if start < haystack.len() {
                for (slot, needle) in found.iter_mut().zip(needles) {
                    *slot = contains(&haystack[start..end], needle);
                }
            }
            let done = finished.fetch_add(1, Ordering::Relaxed) + 1;
            let percent = base + (span as usize * done / chunks) as u8;
            progress.fetch_max(percent, Ordering::Relaxed);
            found
        })
        .collect();
    for chunk in chunk_results {
        for (result, found) in results.iter_mut().zip(chunk) {
            *result |= found;
        }
    }
    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_needles_across_chunk_boundaries() {
        let mut bytes = vec![b'.'; 8 * 1024 * 1024];
        let second = bytes.len() / 16;
        let start = second - 3;
        bytes[start..start + 7].copy_from_slice(b"needle2");
        let progress = AtomicU8::new(0);
        let found = find_needles(&bytes, [&b"needle1"[..], b"needle2"], &progress, 20, 30);
        assert_eq!(found, [false, true]);
        assert_eq!(progress.load(Ordering::Relaxed), 50);
    }

    #[test]
    fn reports_absent_needles() {
        let progress = AtomicU8::new(0);
        assert_eq!(
            find_needles(b"nothing here", [&b"/Encrypt"[..]], &progress, 20, 30),
            [false]
        );
    }
}
