use lopdf::{Dictionary, Document, Object, ObjectId};

const OWNED_PREFIX: &str = "swiftleaf-";
const OWNED_MARKER: &[u8] = b"swiftleaf-";
const MAX_UNDO: usize = 50;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PdfRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl PdfRect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn translate(self, dx: f32, dy: f32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            ..self
        }
    }

    pub fn intersection(self, other: Self) -> Option<Self> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        (right > x && bottom > y).then(|| Self::new(x, y, right - x, bottom - y))
    }

    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.right() && y >= self.y && y <= self.bottom()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageSpace {
    pub media: PdfRect,
    pub crop: PdfRect,
    pub rotate: u16,
}

impl PageSpace {
    pub fn from_boxes(media: PdfRect, crop: PdfRect, rotate: u16) -> Self {
        Self {
            media,
            crop,
            rotate: rotate % 360 / 90 * 90,
        }
    }

    pub fn width(self) -> f32 {
        self.crop.w
    }

    pub fn height(self) -> f32 {
        self.crop.h
    }

    pub fn display_size(self) -> (f32, f32) {
        if self.rotate % 180 == 90 {
            (self.crop.h, self.crop.w)
        } else {
            (self.crop.w, self.crop.h)
        }
    }

    /// Convert a top-left rect in MediaBox space (as produced by text
    /// extraction) into top-left CropBox space.
    pub fn from_media(self, rect: PdfRect) -> PdfRect {
        let crop_left = self.crop.x - self.media.x;
        let crop_top = (self.media.y + self.media.h) - (self.crop.y + self.crop.h);
        rect.translate(-crop_left, -crop_top)
    }

    /// Convert an absolute PDF rect (bottom-left origin) into top-left
    /// CropBox space.
    pub fn from_pdf(self, rect: PdfRect) -> PdfRect {
        PdfRect {
            x: rect.x - self.crop.x,
            y: (self.crop.y + self.crop.h) - (rect.y + rect.h),
            w: rect.w,
            h: rect.h,
        }
    }

    /// Convert top-left CropBox space into an absolute PDF rect.
    pub fn to_pdf(self, rect: PdfRect) -> PdfRect {
        PdfRect {
            x: self.crop.x + rect.x,
            y: self.crop.y + self.crop.h - rect.y - rect.h,
            w: rect.w,
            h: rect.h,
        }
    }

    /// Apply the page's intrinsic `/Rotate` to a top-left CropBox rect.
    pub fn intrinsic(self, rect: PdfRect) -> PdfRect {
        let (w, h) = (self.crop.w, self.crop.h);
        match self.rotate {
            90 => PdfRect::new(h - rect.bottom(), rect.x, rect.h, rect.w),
            180 => PdfRect::new(w - rect.right(), h - rect.bottom(), rect.w, rect.h),
            270 => PdfRect::new(rect.y, w - rect.right(), rect.h, rect.w),
            _ => rect,
        }
    }

    /// Invert [`Self::intrinsic`], turning an intrinsically rotated rect back
    /// into unrotated CropBox space.
    pub fn from_intrinsic(self, rect: PdfRect) -> PdfRect {
        let (w, h) = (self.crop.w, self.crop.h);
        match self.rotate {
            90 => PdfRect::new(rect.y, h - rect.right(), rect.h, rect.w),
            180 => PdfRect::new(w - rect.right(), h - rect.bottom(), rect.w, rect.h),
            270 => PdfRect::new(w - rect.bottom(), rect.x, rect.h, rect.w),
            _ => rect,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AnnotationKind {
    Highlight,
    Underline,
    Strike,
    Ink,
    Rect,
    Ellipse,
    Arrow,
    Text,
}

impl AnnotationKind {
    pub fn id(self) -> &'static str {
        match self {
            Self::Highlight => "highlight",
            Self::Underline => "underline",
            Self::Strike => "strike",
            Self::Ink => "ink",
            Self::Rect => "rect",
            Self::Ellipse => "ellipse",
            Self::Arrow => "arrow",
            Self::Text => "text",
        }
    }

    pub fn is_markup(self) -> bool {
        matches!(self, Self::Highlight | Self::Underline | Self::Strike)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Annotation {
    pub id: u64,
    pub page: usize,
    pub kind: AnnotationKind,
    pub color: [f32; 3],
    pub rect: PdfRect,
    pub quads: Vec<PdfRect>,
    pub points: Vec<(f32, f32)>,
    pub text: String,
    pub stroke_width: f32,
    pub author: String,
    pub modified: String,
}

impl Annotation {
    pub fn new(id: u64, page: usize, kind: AnnotationKind, rect: PdfRect) -> Self {
        Self {
            id,
            page,
            kind,
            color: [1.0, 0.84, 0.28],
            rect,
            quads: Vec::new(),
            points: Vec::new(),
            text: String::new(),
            stroke_width: 1.6,
            author: String::new(),
            modified: String::new(),
        }
    }
}

#[derive(Default)]
pub struct AnnotationStore {
    annotations: Vec<Annotation>,
    dirty: bool,
    undo: Vec<Vec<Annotation>>,
    redo: Vec<Vec<Annotation>>,
    next_id: u64,
}

impl AnnotationStore {
    pub fn from_annotations(annotations: Vec<Annotation>) -> Self {
        let next_id = annotations.iter().map(|a| a.id).max().unwrap_or(0) + 1;
        Self {
            annotations,
            next_id,
            ..Self::default()
        }
    }

    pub fn annotations(&self) -> &[Annotation] {
        &self.annotations
    }

    pub fn on_page(&self, page: usize) -> impl Iterator<Item = &Annotation> {
        self.annotations.iter().filter(move |a| a.page == page)
    }

    pub fn get(&self, id: u64) -> Option<&Annotation> {
        self.annotations.iter().find(|a| a.id == id)
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn mark_clean(&mut self) {
        self.dirty = false;
    }

    pub fn is_empty(&self) -> bool {
        self.annotations.is_empty()
    }

    pub fn next_id(&self) -> u64 {
        self.next_id
    }

    fn snapshot(&mut self) {
        self.undo.push(self.annotations.clone());
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn add(&mut self, annotation: Annotation) {
        self.snapshot();
        self.next_id = self.next_id.max(annotation.id + 1);
        self.annotations.push(annotation);
        self.dirty = true;
    }

    pub fn update(&mut self, annotation: Annotation) {
        let Some(index) = self.annotations.iter().position(|a| a.id == annotation.id) else {
            return;
        };
        self.snapshot();
        self.annotations[index] = annotation;
        self.dirty = true;
    }

    pub fn remove(&mut self, id: u64) -> Option<Annotation> {
        let index = self.annotations.iter().position(|a| a.id == id)?;
        self.snapshot();
        self.dirty = true;
        Some(self.annotations.remove(index))
    }

    pub fn replace_all(&mut self, annotations: Vec<Annotation>) {
        self.snapshot();
        self.annotations = annotations;
        self.dirty = true;
    }

    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        self.redo
            .push(std::mem::replace(&mut self.annotations, previous));
        self.dirty = true;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo
            .push(std::mem::replace(&mut self.annotations, next));
        self.dirty = true;
        true
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

pub fn has_owned_annotations(bytes: &[u8]) -> bool {
    bytes
        .windows(OWNED_MARKER.len())
        .any(|window| window == OWNED_MARKER)
}

/// Remove Swiftleaf-owned annotations from the rendered document, returning
/// the render bytes plus the editable annotation model.
pub fn load_owned(bytes: &[u8]) -> Result<(Vec<u8>, Vec<Annotation>), String> {
    if !has_owned_annotations(bytes) {
        return Ok((bytes.to_vec(), Vec::new()));
    }
    let mut doc = Document::load_mem(bytes).map_err(|err| format!("could not read PDF: {err}"))?;
    let pages = doc.get_pages();
    let mut annotations = Vec::new();
    let mut removed = false;
    for (number, page_id) in pages {
        let space = page_space(&doc, page_id);
        let Some(page_dict) = doc.get_object(page_id).and_then(Object::as_dict).ok() else {
            continue;
        };
        let Some(annots) = page_dict
            .get(b"Annots")
            .ok()
            .and_then(|object| deref(&doc, object).as_array().ok())
        else {
            continue;
        };
        let mut keep = Vec::with_capacity(annots.len());
        let mut owned_refs = Vec::new();
        for entry in annots {
            let Ok(reference) = entry.as_reference() else {
                keep.push(entry.clone());
                continue;
            };
            let Some(dict) = doc.get_object(reference).and_then(Object::as_dict).ok() else {
                keep.push(entry.clone());
                continue;
            };
            if let Some(annotation) = parse_owned(dict, space, number as usize - 1) {
                annotations.push(annotation);
                owned_refs.push(reference);
            } else {
                keep.push(entry.clone());
            }
        }
        if owned_refs.is_empty() {
            continue;
        }
        removed = true;
        if let Ok(page_dict) = doc.get_object_mut(page_id).and_then(Object::as_dict_mut) {
            page_dict.set("Annots", Object::Array(keep));
        }
        for reference in owned_refs {
            doc.delete_object(reference);
        }
    }
    if !removed {
        return Ok((bytes.to_vec(), Vec::new()));
    }
    let mut stripped = Vec::with_capacity(bytes.len());
    doc.save_to(&mut stripped)
        .map_err(|err| format!("could not strip annotations: {err}"))?;
    Ok((stripped, annotations))
}

fn parse_owned(dict: &Dictionary, space: PageSpace, page: usize) -> Option<Annotation> {
    let name = dict.get(b"NM").ok()?;
    let name = name
        .as_str()
        .or_else(|_| name.as_name())
        .ok()
        .and_then(|raw| std::str::from_utf8(raw).ok())?;
    let id = name.strip_prefix(OWNED_PREFIX)?.parse().ok()?;
    let subtype = dict
        .get(b"Subtype")
        .ok()
        .and_then(|object| object.as_name().ok())
        .and_then(|raw| std::str::from_utf8(raw).ok())
        .unwrap_or("Highlight");
    let kind = match subtype {
        "Underline" => AnnotationKind::Underline,
        "StrikeOut" => AnnotationKind::Strike,
        "Ink" => AnnotationKind::Ink,
        "Square" => AnnotationKind::Rect,
        "Circle" => AnnotationKind::Ellipse,
        "Line" => AnnotationKind::Arrow,
        "FreeText" => AnnotationKind::Text,
        _ => AnnotationKind::Highlight,
    };
    let rect = dict.get(b"Rect").ok().and_then(rect_from_object)?;
    let rect = space.from_pdf(rect);
    let mut annotation = Annotation::new(id, page, kind, rect);
    annotation.color = dict
        .get(b"C")
        .ok()
        .and_then(color_from_object)
        .unwrap_or([1.0, 0.84, 0.28]);
    annotation.quads = dict
        .get(b"QuadPoints")
        .ok()
        .and_then(|object| quads_from_object(object, space))
        .unwrap_or_default();
    annotation.points = dict
        .get(b"InkList")
        .ok()
        .and_then(|object| ink_from_object(object, space))
        .unwrap_or_default();
    annotation.text = dict
        .get(b"Contents")
        .ok()
        .and_then(|object| object.as_str().ok())
        .map(text_from_pdf)
        .unwrap_or_default();
    annotation.author = dict
        .get(b"T")
        .ok()
        .and_then(|object| object.as_str().ok())
        .map(text_from_pdf)
        .unwrap_or_default();
    annotation.modified = dict
        .get(b"M")
        .ok()
        .and_then(|object| object.as_str().ok())
        .map(text_from_pdf)
        .unwrap_or_default();
    annotation.stroke_width = dict
        .get(b"BS")
        .ok()
        .and_then(|object| object.as_dict().ok())
        .and_then(|border| border.get(b"W").ok())
        .and_then(|width| width.as_float().ok())
        .unwrap_or(1.6);
    Some(annotation)
}

fn rect_from_object(object: &Object) -> Option<PdfRect> {
    let values = numbers(object)?;
    if values.len() < 4 {
        return None;
    }
    let x0 = values[0].min(values[2]);
    let y0 = values[1].min(values[3]);
    Some(PdfRect::new(
        x0,
        y0,
        (values[2] - values[0]).abs(),
        (values[3] - values[1]).abs(),
    ))
}

fn color_from_object(object: &Object) -> Option<[f32; 3]> {
    let values = numbers(object)?;
    let component = |index: usize, fallback: f32| values.get(index).copied().unwrap_or(fallback);
    Some([component(0, 0.0), component(1, 0.0), component(2, 0.0)])
}

fn quads_from_object(object: &Object, space: PageSpace) -> Option<Vec<PdfRect>> {
    let values = numbers(object)?;
    let mut quads = Vec::new();
    for chunk in values.chunks_exact(8) {
        let xs = [chunk[0], chunk[2], chunk[4], chunk[6]];
        let ys = [chunk[1], chunk[3], chunk[5], chunk[7]];
        let x0 = xs.iter().copied().fold(f32::INFINITY, f32::min);
        let x1 = xs.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let y0 = ys.iter().copied().fold(f32::INFINITY, f32::min);
        let y1 = ys.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        quads.push(space.from_pdf(PdfRect::new(x0, y0, x1 - x0, y1 - y0)));
    }
    Some(quads)
}

fn ink_from_object(object: &Object, space: PageSpace) -> Option<Vec<(f32, f32)>> {
    let lists = object.as_array().ok()?;
    let first = lists.first()?;
    let values = numbers(first)?;
    let mut points = Vec::new();
    for pair in values.chunks_exact(2) {
        let rect = space.from_pdf(PdfRect::new(pair[0], pair[1], 0.0, 0.0));
        points.push((rect.x, rect.y));
    }
    Some(points)
}

fn numbers(object: &Object) -> Option<Vec<f32>> {
    object
        .as_array()
        .ok()?
        .iter()
        .map(|value| value.as_float().ok())
        .collect()
}

fn text_from_pdf(raw: &[u8]) -> String {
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

pub(crate) fn page_space(doc: &Document, page_id: ObjectId) -> PageSpace {
    let media = inherited_rect(doc, page_id, b"MediaBox")
        .unwrap_or_else(|| PdfRect::new(0.0, 0.0, 612.0, 792.0));
    let crop = inherited_rect(doc, page_id, b"CropBox")
        .and_then(|crop| {
            let x0 = crop.x.max(media.x);
            let y0 = crop.y.max(media.y);
            let x1 = (crop.x + crop.w).min(media.x + media.w);
            let y1 = (crop.y + crop.h).min(media.y + media.h);
            (x1 > x0 && y1 > y0).then(|| PdfRect::new(x0, y0, x1 - x0, y1 - y0))
        })
        .unwrap_or(media);
    let rotate = inherited_value(doc, page_id, b"Rotate")
        .and_then(|value| value.as_float().ok())
        .map(|degrees| (degrees.round() as i32).rem_euclid(360) as u16)
        .unwrap_or(0);
    PageSpace::from_boxes(media, crop, rotate)
}

fn inherited_rect(doc: &Document, page_id: ObjectId, key: &[u8]) -> Option<PdfRect> {
    let object = inherited_value(doc, page_id, key)?;
    rect_from_object(object)
}

fn inherited_value<'a>(doc: &'a Document, page_id: ObjectId, key: &[u8]) -> Option<&'a Object> {
    let mut current = page_id;
    for _ in 0..32 {
        let dict = doc.get_object(current).and_then(Object::as_dict).ok()?;
        if let Ok(value) = dict.get(key) {
            return Some(deref(doc, value));
        }
        let parent = dict.get(b"Parent").ok()?;
        current = parent.as_reference().ok()?;
    }
    None
}

fn deref<'a>(doc: &'a Document, object: &'a Object) -> &'a Object {
    match object.as_reference() {
        Ok(id) => doc.get_object(id).unwrap_or(object),
        Err(_) => object,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_with_annotation() -> Vec<u8> {
        let objects: Vec<Vec<u8>> = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Annots [5 0 R 6 0 R] >>"
                .to_vec(),
            b"<< /Length 0 >>\nstream\n\nendstream".to_vec(),
            b"<< /Type /Annot /Subtype /Highlight /Rect [10 20 60 40] /NM (swiftleaf-42) /C [1 0.8 0.2] /QuadPoints [10 40 60 40 10 20 60 20] /T (Me) >>".to_vec(),
            b"<< /Type /Annot /Subtype /Text /Rect [0 0 10 10] /NM (third-party) >>".to_vec(),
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
    fn text_spans_convert_from_media_to_crop_space() {
        let space = PageSpace::from_boxes(
            PdfRect::new(0.0, 0.0, 200.0, 100.0),
            PdfRect::new(10.0, 10.0, 150.0, 80.0),
            0,
        );
        let span = space.from_media(PdfRect::new(20.0, 20.0, 30.0, 10.0));
        assert_eq!(span, PdfRect::new(10.0, 10.0, 30.0, 10.0));
        let pdf = space.to_pdf(span);
        assert_eq!(pdf, PdfRect::new(20.0, 70.0, 30.0, 10.0));
        assert_eq!(space.from_pdf(pdf), span);
    }

    #[test]
    fn intrinsic_rotation_maps_rect_corners() {
        let space = PageSpace::from_boxes(
            PdfRect::new(0.0, 0.0, 200.0, 100.0),
            PdfRect::new(0.0, 0.0, 200.0, 100.0),
            90,
        );
        assert_eq!(space.intrinsic(PdfRect::new(0.0, 0.0, 10.0, 20.0)).x, 80.0);
        assert_eq!(space.intrinsic(PdfRect::new(0.0, 0.0, 10.0, 20.0)).y, 0.0);
        assert_eq!(space.intrinsic(PdfRect::new(0.0, 0.0, 10.0, 20.0)).w, 20.0);

        let space = PageSpace::from_boxes(
            PdfRect::new(0.0, 0.0, 200.0, 100.0),
            PdfRect::new(0.0, 0.0, 200.0, 100.0),
            180,
        );
        assert_eq!(
            space.intrinsic(PdfRect::new(0.0, 0.0, 10.0, 20.0)),
            PdfRect::new(190.0, 80.0, 10.0, 20.0)
        );
        assert_eq!(space.display_size(), (200.0, 100.0), "180 keeps dimensions");
    }

    #[test]
    fn load_owned_strips_owned_and_keeps_third_party_annotations() {
        let bytes = sample_with_annotation();
        let (stripped, annotations) = load_owned(&bytes).unwrap();
        assert_eq!(annotations.len(), 1);
        let annotation = &annotations[0];
        assert_eq!(annotation.id, 42);
        assert_eq!(annotation.kind, AnnotationKind::Highlight);
        assert_eq!(annotation.rect, PdfRect::new(10.0, 60.0, 50.0, 20.0));
        assert_eq!(annotation.quads.len(), 1);
        assert_eq!(annotation.author, "Me");
        assert!(!stripped.windows(10).any(|window| window == b"swiftleaf-"));
        assert!(
            stripped
                .windows(b"third-party".len())
                .any(|window| window == b"third-party")
        );
        assert!(!has_owned_annotations(&stripped));
    }

    #[test]
    fn store_tracks_undo_redo_and_ids() {
        let mut store = AnnotationStore::default();
        store.add(Annotation::new(
            7,
            0,
            AnnotationKind::Rect,
            PdfRect::new(0.0, 0.0, 10.0, 10.0),
        ));
        assert_eq!(store.annotations().len(), 1);
        assert!(store.can_undo());
        assert!(store.undo());
        assert!(store.annotations().is_empty());
        assert!(store.redo());
        assert_eq!(store.annotations().len(), 1);
        assert_eq!(store.next_id(), 8);
        assert!(store.remove(7).is_some());
        assert!(store.is_empty());
    }
}
