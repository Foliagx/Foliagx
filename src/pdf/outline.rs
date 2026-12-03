use pdf_extract::Document;

use super::OutlineItem;

struct Entry {
    level: usize,
    title: String,
    page: usize,
}

pub(crate) fn parse(doc: &Document, page_count: usize) -> Vec<OutlineItem> {
    let toc = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| doc.get_toc())) {
        Ok(Ok(toc)) => toc,
        Ok(Err(err)) => {
            tracing::debug!("no usable outline: {err}");
            return Vec::new();
        }
        Err(_) => {
            tracing::debug!("outline parsing panicked");
            return Vec::new();
        }
    };
    let entries: Vec<Entry> = toc
        .toc
        .into_iter()
        .map(|entry| Entry {
            level: entry.level,
            title: entry.title,
            page: entry.page,
        })
        .collect();
    let mut pos = 0;
    build_level(&entries, &mut pos, 1, page_count)
}

fn build_level(
    entries: &[Entry],
    pos: &mut usize,
    level: usize,
    page_count: usize,
) -> Vec<OutlineItem> {
    let mut items = Vec::new();
    while *pos < entries.len() {
        let entry = &entries[*pos];
        if entry.level < level {
            break;
        }
        if entry.level > level {
            // An orphaned deeper entry: skip it instead of inventing a parent.
            *pos += 1;
            continue;
        }
        *pos += 1;
        let children = if *pos < entries.len() && entries[*pos].level > level {
            build_level(entries, pos, level + 1, page_count)
        } else {
            Vec::new()
        };
        items.push(OutlineItem {
            title: entry.title.clone(),
            page: entry.page.saturating_sub(1),
            children,
        });
    }
    let last = page_count.saturating_sub(1);
    for item in &mut items {
        clamp_page(item, last);
    }
    items
}

fn clamp_page(item: &mut OutlineItem, last: usize) {
    item.page = item.page.min(last);
    for child in &mut item.children {
        clamp_page(child, last);
    }
}
