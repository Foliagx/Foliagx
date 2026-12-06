use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat};
use std::path::Path;

use super::annotations::{
    Annotation, AnnotationKind, AnnotationStore, PageSpace, PdfRect, page_space,
};
use super::appearance;

pub fn is_signed(bytes: &[u8]) -> bool {
    contains(bytes, b"/ByteRange")
        || contains(bytes, b"/Type/Sig")
        || contains(bytes, b"/Type /Sig")
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

pub fn write_annotations(bytes: &[u8], store: &AnnotationStore) -> Result<Vec<u8>, String> {
    let annotations = store.annotations();
    if annotations.is_empty() {
        return Ok(bytes.to_vec());
    }
    let mut doc = Document::load_mem(bytes).map_err(|err| format!("could not read PDF: {err}"))?;
    let pages = doc.get_pages();
    for annotation in annotations {
        let Some(page_id) = pages.get(&(annotation.page as u32 + 1)).copied() else {
            continue;
        };
        let space = page_space(&doc, page_id);
        let object_id = add_annotation(&mut doc, annotation, space);
        attach(&mut doc, page_id, object_id);
    }
    let mut out = Vec::with_capacity(bytes.len() + 4096);
    doc.save_to(&mut out)
        .map_err(|err| format!("could not write PDF: {err}"))?;
    Ok(out)
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "document.pdf".into());
    let backup = path.with_file_name(format!("{file_name}.swiftleaf.bak"));
    if path.exists() {
        std::fs::copy(path, &backup)
            .map_err(|err| format!("could not back up {}: {err}", path.display()))?;
    }
    let temp = path.with_file_name(format!("{file_name}.swiftleaf.tmp"));
    std::fs::write(&temp, bytes)
        .map_err(|err| format!("could not write {}: {err}", temp.display()))?;
    std::fs::rename(&temp, path).map_err(|err| {
        let _ = std::fs::remove_file(&temp);
        format!("could not replace {}: {err}", path.display())
    })
}

fn add_annotation(doc: &mut Document, annotation: &Annotation, space: PageSpace) -> ObjectId {
    let rect = space.to_pdf(annotation.rect);
    let appearance = appearance::form_xobject(annotation, space);
    let mut form = appearance.form;
    if let Some((image, smask)) = appearance.image {
        let smask_id = doc.add_object(smask);
        let mut dict = image.dict.clone();
        dict.set("SMask", Object::Reference(smask_id));
        let image_id = doc.add_object(Stream::new(dict, image.content));
        if let Ok(resources) = form
            .dict
            .get_mut(b"Resources")
            .and_then(Object::as_dict_mut)
            && let Ok(xobjects) = resources.get_mut(b"XObject").and_then(Object::as_dict_mut)
        {
            xobjects.set("Im0", Object::Reference(image_id));
        }
    }
    let form_id = doc.add_object(form);

    let mut dict = Dictionary::new();
    dict.set("Type", "Annot");
    dict.set("Subtype", subtype(annotation.kind));
    dict.set(*b"Rect", rect_array(rect));
    dict.set("C", color_array(annotation.color));
    dict.set(
        "NM",
        Object::String(
            format!("swiftleaf-{}", annotation.id).into_bytes(),
            StringFormat::Literal,
        ),
    );
    if !annotation.author.is_empty() {
        dict.set("T", text_string(&annotation.author));
    }
    if !annotation.modified.is_empty() {
        dict.set("M", text_string(&annotation.modified));
    }
    if annotation.kind == AnnotationKind::Text && !annotation.text.is_empty() {
        dict.set("Contents", text_string(&annotation.text));
        dict.set(
            "DA",
            Object::String(b"/Helv 12 Tf 0 g".to_vec(), StringFormat::Literal),
        );
    }
    if annotation.kind.is_markup() {
        let quads = if annotation.quads.is_empty() {
            vec![annotation.rect]
        } else {
            annotation.quads.clone()
        };
        dict.set("QuadPoints", quad_array(&quads, space));
    }
    if annotation.kind == AnnotationKind::Ink {
        dict.set("InkList", ink_array(annotation, space));
    }
    if annotation.kind == AnnotationKind::Arrow {
        let (start, end) = arrow_points(annotation);
        let start = space.to_pdf(PdfRect::new(start.0, start.1, 0.0, 0.0));
        let end = space.to_pdf(PdfRect::new(end.0, end.1, 0.0, 0.0));
        dict.set(
            "L",
            Object::Array(vec![
                Object::Real(start.x),
                Object::Real(start.y),
                Object::Real(end.x),
                Object::Real(end.y),
            ]),
        );
        dict.set(
            "LE",
            Object::Array(vec![
                Object::Name(b"None".to_vec()),
                Object::Name(b"OpenArrow".to_vec()),
            ]),
        );
    }
    let mut border = Dictionary::new();
    border.set("W", Object::Real(annotation.stroke_width));
    border.set("S", Object::Name(b"S".to_vec()));
    dict.set("BS", Object::Dictionary(border));
    let mut ap = Dictionary::new();
    ap.set("N", Object::Reference(form_id));
    dict.set("AP", Object::Dictionary(ap));

    doc.add_object(dict)
}

fn attach(doc: &mut Document, page_id: ObjectId, annotation_id: ObjectId) {
    let Ok(page) = doc.get_object_mut(page_id).and_then(Object::as_dict_mut) else {
        return;
    };
    match page.get_mut(b"Annots") {
        Ok(Object::Array(array)) => array.push(Object::Reference(annotation_id)),
        Ok(Object::Reference(reference)) => {
            let reference = *reference;
            if let Ok(Object::Array(array)) = doc.get_object_mut(reference) {
                array.push(Object::Reference(annotation_id));
            }
        }
        _ => {
            page.set(
                "Annots",
                Object::Array(vec![Object::Reference(annotation_id)]),
            );
        }
    }
}

fn subtype(kind: AnnotationKind) -> &'static str {
    match kind {
        AnnotationKind::Highlight => "Highlight",
        AnnotationKind::Underline => "Underline",
        AnnotationKind::Strike => "StrikeOut",
        AnnotationKind::Ink => "Ink",
        AnnotationKind::Rect => "Square",
        AnnotationKind::Ellipse => "Circle",
        AnnotationKind::Arrow => "Line",
        AnnotationKind::Text => "FreeText",
    }
}

fn text_string(text: &str) -> Object {
    let mut bytes = vec![0xFE, 0xFF];
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_be_bytes());
    }
    Object::String(bytes, StringFormat::Hexadecimal)
}

fn rect_array(rect: PdfRect) -> Object {
    Object::Array(vec![
        Object::Real(rect.x),
        Object::Real(rect.y),
        Object::Real(rect.right()),
        Object::Real(rect.bottom()),
    ])
}

fn color_array(color: [f32; 3]) -> Object {
    Object::Array(color.iter().map(|value| Object::Real(*value)).collect())
}

fn quad_array(quads: &[PdfRect], space: PageSpace) -> Object {
    let mut values = Vec::with_capacity(quads.len() * 8);
    for quad in quads {
        let pdf = space.to_pdf(*quad);
        let left = pdf.x;
        let right = pdf.right();
        let top = pdf.bottom();
        let bottom = pdf.y;
        for (x, y) in [(left, top), (right, top), (left, bottom), (right, bottom)] {
            values.push(Object::Real(x));
            values.push(Object::Real(y));
        }
    }
    Object::Array(values)
}

fn ink_array(annotation: &Annotation, space: PageSpace) -> Object {
    let mut points = Vec::with_capacity(annotation.points.len() * 2);
    for (x, y) in &annotation.points {
        let pdf = space.to_pdf(PdfRect::new(*x, *y, 0.0, 0.0));
        points.push(Object::Real(pdf.x));
        points.push(Object::Real(pdf.y));
    }
    Object::Array(vec![Object::Array(points)])
}

fn arrow_points(annotation: &Annotation) -> ((f32, f32), (f32, f32)) {
    if annotation.points.len() >= 2 {
        return (annotation.points[0], annotation.points[1]);
    }
    let rect = annotation.rect;
    ((rect.x, rect.bottom()), (rect.right(), rect.y))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_pdf() -> Vec<u8> {
        let objects: Vec<Vec<u8>> = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Resources << >> >>".to_vec(),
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
    fn writes_owned_annotation_and_reads_it_back() {
        let bytes = sample_pdf();
        let mut store = AnnotationStore::default();
        let mut highlight = Annotation::new(
            5,
            0,
            AnnotationKind::Highlight,
            PdfRect::new(10.0, 20.0, 40.0, 8.0),
        );
        highlight.quads = vec![highlight.rect];
        highlight.author = "Reader".into();
        let rect = highlight.rect;
        store.add(highlight);
        store.add(Annotation::new(
            6,
            0,
            AnnotationKind::Rect,
            PdfRect::new(40.0, 40.0, 30.0, 20.0),
        ));

        let saved = write_annotations(&bytes, &store).unwrap();
        let (stripped, loaded) = super::super::annotations::load_owned(&saved).unwrap();
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].id, 5);
        assert_eq!(loaded[0].kind, AnnotationKind::Highlight);
        assert_eq!(loaded[0].rect, rect);
        assert_eq!(loaded[0].author, "Reader");
        assert_eq!(loaded[1].kind, AnnotationKind::Rect);
        assert!(!super::super::annotations::has_owned_annotations(&stripped));
    }

    #[test]
    fn round_trips_cjk_free_text() {
        let bytes = sample_pdf();
        let mut store = AnnotationStore::default();
        let mut text = Annotation::new(
            9,
            0,
            AnnotationKind::Text,
            PdfRect::new(20.0, 20.0, 80.0, 30.0),
        );
        text.text = "你好，世界".into();
        store.add(text);

        let saved = write_annotations(&bytes, &store).unwrap();
        let (_, loaded) = super::super::annotations::load_owned(&saved).unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].text, "你好，世界");
    }

    #[test]
    fn detects_signature_markers() {
        assert!(is_signed(b"%PDF /Type /Sig ..."));
        let plain = sample_pdf();
        assert!(!is_signed(&plain));
    }
}
