use std::collections::HashMap;
use std::panic::AssertUnwindSafe;

use lopdf::{Dictionary, Document as LopdfDocument, Object, ObjectId};
use pdf_extract::Document;

use super::OutlineItem;

const MAX_DEPTH: usize = 32;

struct Entry {
    level: usize,
    title: String,
    page: usize,
}

/// Parse the document outline with `lopdf`, preserving URLs and the
/// bold/italic flags that `pdf_extract`'s TOC does not expose.
///
/// Any failure (encrypted/odd file, panic) yields an empty vector; the
/// caller then falls back to [`parse_extract`].
pub(crate) fn parse_bytes(bytes: &[u8], page_count: usize) -> Vec<OutlineItem> {
    let parsed =
        std::panic::catch_unwind(AssertUnwindSafe(|| parse_bytes_inner(bytes, page_count)));
    parsed.ok().flatten().unwrap_or_default()
}

fn parse_bytes_inner(bytes: &[u8], page_count: usize) -> Option<Vec<OutlineItem>> {
    let doc = LopdfDocument::load_mem(bytes).ok()?;
    let root = doc.trailer.get(b"Root").ok()?;
    let catalog = as_dict(&doc, root)?;
    let outlines = as_dict(&doc, catalog.get(b"Outlines").ok()?)?;
    let first = outlines.get(b"First").ok()?;
    let page_map = page_map(&doc);
    let items = parse_siblings(&doc, first, &page_map, page_count, 0);
    if items.is_empty() {
        return None;
    }
    Some(items)
}

fn page_map(doc: &LopdfDocument) -> HashMap<ObjectId, usize> {
    doc.get_pages()
        .into_iter()
        .map(|(number, id)| (id, number.saturating_sub(1) as usize))
        .collect()
}

fn parse_siblings(
    doc: &LopdfDocument,
    first: &Object,
    page_map: &HashMap<ObjectId, usize>,
    page_count: usize,
    depth: usize,
) -> Vec<OutlineItem> {
    if depth > MAX_DEPTH {
        return Vec::new();
    }
    let mut items = Vec::new();
    let mut current = Some(first);
    while let Some(object) = current {
        let Some(node) = as_dict(doc, object) else {
            break;
        };
        let title = node.get(b"Title").ok().map(object_text).unwrap_or_default();
        let (page, url) = resolve_target(doc, node, page_map);
        let children = match node.get(b"First") {
            Ok(child) => parse_siblings(doc, child, page_map, page_count, depth + 1),
            Err(_) => Vec::new(),
        };
        let flags = node
            .get(b"F")
            .ok()
            .and_then(|value| value.as_float().ok())
            .map(|value| value as i64)
            .unwrap_or(0);
        let page = page.unwrap_or(0).min(page_count.saturating_sub(1));
        items.push(OutlineItem {
            title,
            page,
            url,
            bold: flags & 2 != 0,
            italic: flags & 1 != 0,
            children,
        });
        current = node.get(b"Next").ok();
    }
    items
}

fn resolve_target(
    doc: &LopdfDocument,
    node: &Dictionary,
    page_map: &HashMap<ObjectId, usize>,
) -> (Option<usize>, Option<String>) {
    if let Ok(action) = node.get(b"A")
        && let Some(action) = as_dict(doc, action)
    {
        let subtype = action
            .get(b"S")
            .ok()
            .and_then(|value| value.as_name().ok())
            .and_then(|raw| std::str::from_utf8(raw).ok())
            .unwrap_or("");
        if subtype == "URI" {
            if let Ok(uri) = action.get(b"URI") {
                let url = object_text(uri);
                if !url.is_empty() {
                    return (None, Some(url));
                }
            }
        }
        if matches!(subtype, "GoTo" | "GoToR")
            && let Ok(dest) = action.get(b"D")
        {
            return (dest_page(doc, dest, page_map), None);
        }
    }
    if let Ok(dest) = node.get(b"Dest") {
        if let Some(url) = object_url(dest) {
            return (None, Some(url));
        }
        return (dest_page(doc, dest, page_map), None);
    }
    (None, None)
}

fn dest_page(
    doc: &LopdfDocument,
    dest: &Object,
    page_map: &HashMap<ObjectId, usize>,
) -> Option<usize> {
    match dest {
        Object::Array(items) => items.first().and_then(|first| match first {
            Object::Reference(id) => page_map.get(id).copied(),
            Object::Integer(number) => page_number(*number),
            _ => None,
        }),
        Object::Reference(id) => {
            if let Some(page) = page_map.get(id).copied() {
                return Some(page);
            }
            let object = doc.get_object(*id).ok()?;
            dest_page(doc, object, page_map)
        }
        Object::String(name, _) => named_dest(doc, name, page_map),
        Object::Name(name) => named_dest(doc, name, page_map),
        _ => None,
    }
}

fn page_number(number: i64) -> Option<usize> {
    (number >= 1).then(|| (number - 1) as usize)
}

fn named_dest(
    doc: &LopdfDocument,
    name: &[u8],
    page_map: &HashMap<ObjectId, usize>,
) -> Option<usize> {
    let root = doc.trailer.get(b"Root").ok()?;
    let catalog = as_dict(doc, root)?;
    // Modern name tree: /Names << /Dests << /Names [(a) (b)] >> >>.
    if let Some(names) = catalog.get(b"Names").ok().and_then(|o| as_dict(doc, o))
        && let Some(dests) = names.get(b"Dests").ok().and_then(|o| as_dict(doc, o))
        && let Ok(entries) = dests.get(b"Names").and_then(Object::as_array)
    {
        let mut index = 0;
        while index + 1 < entries.len() {
            if entries[index].as_str().ok() == Some(name) {
                return dest_page(doc, &entries[index + 1], page_map);
            }
            index += 2;
        }
    }
    // Legacy dictionary: /Dests << (name) [..] >>.
    if let Some(dests) = catalog.get(b"Dests").ok().and_then(|o| as_dict(doc, o))
        && let Ok(dest) = dests.get(name)
    {
        return dest_page(doc, dest, page_map);
    }
    None
}

fn object_url(object: &Object) -> Option<String> {
    let text = object_text(object);
    let lower = text.to_ascii_lowercase();
    (lower.starts_with("http://") || lower.starts_with("https://")).then_some(text)
}

fn object_text(object: &Object) -> String {
    match object {
        Object::String(raw, _) => decode_text(raw),
        Object::Name(raw) => String::from_utf8_lossy(raw).into_owned(),
        Object::Reference(id) => {
            // Callers that need dereferencing resolve references themselves;
            // a bare reference has no text.
            let _ = id;
            String::new()
        }
        _ => String::new(),
    }
}

fn decode_text(raw: &[u8]) -> String {
    if let Some(body) = raw.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = body
            .chunks_exact(2)
            .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(raw).into_owned()
    }
}

fn as_dict<'a>(doc: &'a LopdfDocument, object: &'a Object) -> Option<&'a Dictionary> {
    match object {
        Object::Dictionary(dict) => Some(dict),
        Object::Reference(id) => doc.get_object(*id).ok()?.as_dict().ok(),
        _ => None,
    }
}

/// Fallback parser based on `pdf_extract`'s table of contents.
pub(crate) fn parse_extract(doc: &Document, page_count: usize) -> Vec<OutlineItem> {
    let toc = match std::panic::catch_unwind(AssertUnwindSafe(|| doc.get_toc())) {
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
            url: None,
            bold: false,
            italic: false,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_pdf() -> Vec<u8> {
        // Catalog -> Outlines -> First item with a child, a URI action and a
        // GoTo destination. Page objects are 3 and 4.
        let objects: Vec<Vec<u8>> = vec![
            b"<< /Type /Catalog /Pages 2 0 R /Outlines 5 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] >>".to_vec(),
            b"<< /Type /Outlines /First 6 0 R /Last 7 0 R >>".to_vec(),
            b"<< /Title (Parent) /F 3 /First 8 0 R /Next 7 0 R >>".to_vec(),
            b"<< /Title (External) /A << /S /URI /URI (https://example.com) >> >>".to_vec(),
            b"<< /Title (Child) /Dest [3 0 R /Fit] >>".to_vec(),
        ];
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut offsets = vec![0usize];
        for (index, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
            pdf.extend_from_slice(object);
            pdf.extend_from_slice(b"\nendobj\n");
        }
        let xref = pdf.len();
        pdf.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
        pdf.extend_from_slice(b"0000000000 65535 f \n");
        for offset in offsets.iter().skip(1) {
            pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        pdf.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        pdf
    }

    #[test]
    fn parses_nested_outline_with_url_and_flags() {
        let items = parse_bytes(&sample_pdf(), 2);
        assert_eq!(items.len(), 2);
        let parent = &items[0];
        assert_eq!(parent.title, "Parent");
        assert!(parent.bold && parent.italic, "flags 3 => bold+italic");
        assert_eq!(parent.children.len(), 1);
        assert_eq!(parent.children[0].title, "Child");
        assert_eq!(parent.children[0].page, 0);
        let external = &items[1];
        assert_eq!(external.title, "External");
        assert_eq!(external.url.as_deref(), Some("https://example.com"));
    }

    #[test]
    fn invalid_bytes_yield_no_outline() {
        assert!(parse_bytes(b"not a pdf", 3).is_empty());
    }
}
