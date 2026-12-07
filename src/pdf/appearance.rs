use fontdue::{Font, FontSettings};
use lopdf::{Dictionary, Object, Stream};

use super::annotations::{Annotation, AnnotationKind, PageSpace, PdfRect};

pub struct Appearance {
    pub form: Stream,
    pub image: Option<(Stream, Stream)>,
}

pub fn form_xobject(annotation: &Annotation, space: PageSpace) -> Appearance {
    if annotation.kind == AnnotationKind::Text {
        return text_appearance(annotation, space);
    }
    let mut resources = Dictionary::new();
    let mut content = String::new();
    let base = space.to_pdf(annotation.rect);
    let local = |rect: PdfRect| {
        let rect = space.to_pdf(rect);
        PdfRect::new(rect.x - base.x, rect.y - base.y, rect.w, rect.h)
    };
    let width = base.w.max(0.1);
    let height = base.h.max(0.1);
    match annotation.kind {
        AnnotationKind::Highlight => {
            let mut graphics = Dictionary::new();
            graphics.set("Type", "ExtGState");
            graphics.set("ca", 0.35_f32);
            graphics.set("CA", 0.35_f32);
            resources.set(
                "ExtGState",
                Dictionary::from_iter([("GS0".to_string(), Object::Dictionary(graphics))]),
            );
            content.push_str("q /GS0 gs ");
            content.push_str(&color_fill(annotation.color));
            let quads = if annotation.quads.is_empty() {
                vec![annotation.rect]
            } else {
                annotation.quads.clone()
            };
            for quad in quads {
                let quad = local(quad);
                content.push_str(&format!(
                    "{} {} {} {} re f ",
                    number(quad.x),
                    number(quad.y),
                    number(quad.w),
                    number(quad.h)
                ));
            }
            content.push_str("Q\n");
        }
        AnnotationKind::Underline | AnnotationKind::Strike => {
            content.push_str("q ");
            content.push_str(&color_stroke(annotation.color));
            content.push_str(&format!("{} w ", number(annotation.stroke_width)));
            let quads = if annotation.quads.is_empty() {
                vec![annotation.rect]
            } else {
                annotation.quads.clone()
            };
            for quad in quads {
                let y = if annotation.kind == AnnotationKind::Underline {
                    quad.bottom() - annotation.stroke_width.max(1.0)
                } else {
                    quad.y + quad.h * 0.5
                };
                let line = local(PdfRect::new(
                    quad.x,
                    y,
                    quad.w,
                    annotation.stroke_width.max(1.0),
                ));
                content.push_str(&format!(
                    "{} {} m {} {} l S ",
                    number(line.x),
                    number(line.y + line.h * 0.5),
                    number(line.x + line.w),
                    number(line.y + line.h * 0.5)
                ));
            }
            content.push_str("Q\n");
        }
        AnnotationKind::Rect => {
            content.push_str("q ");
            content.push_str(&color_stroke(annotation.color));
            content.push_str(&format!(
                "{} w 0 0 {} {} re S Q\n",
                number(annotation.stroke_width),
                number(width),
                number(height)
            ));
        }
        AnnotationKind::Ellipse => {
            content.push_str("q ");
            content.push_str(&color_stroke(annotation.color));
            content.push_str(&format!("{} w ", number(annotation.stroke_width)));
            content.push_str(&ellipse_path(PdfRect::new(0.0, 0.0, width, height)));
            content.push_str("S Q\n");
        }
        AnnotationKind::Arrow => {
            let (start, end) = arrow_points(annotation);
            let start = {
                let point = space.to_pdf(PdfRect::new(start.0, start.1, 0.0, 0.0));
                (point.x - base.x, point.y - base.y)
            };
            let end = {
                let point = space.to_pdf(PdfRect::new(end.0, end.1, 0.0, 0.0));
                (point.x - base.x, point.y - base.y)
            };
            content.push_str("q ");
            content.push_str(&color_stroke(annotation.color));
            content.push_str(&format!("{} w ", number(annotation.stroke_width)));
            content.push_str(&format!(
                "{} {} m {} {} l S ",
                number(start.0),
                number(start.1),
                number(end.0),
                number(end.1)
            ));
            let dx = end.0 - start.0;
            let dy = end.1 - start.1;
            let length = (dx * dx + dy * dy).sqrt().max(1.0);
            let size = (8.0 + annotation.stroke_width * 2.0).min(length * 0.6);
            let ux = dx / length;
            let uy = dy / length;
            let left = (
                end.0 - ux * size + uy * size * 0.5,
                end.1 - uy * size - ux * size * 0.5,
            );
            let right = (
                end.0 - ux * size - uy * size * 0.5,
                end.1 - uy * size + ux * size * 0.5,
            );
            content.push_str(&format!(
                "{} {} m {} {} l {} {} m {} {} l S Q\n",
                number(end.0),
                number(end.1),
                number(left.0),
                number(left.1),
                number(end.0),
                number(end.1),
                number(right.0),
                number(right.1)
            ));
        }
        AnnotationKind::Ink => {
            content.push_str("q ");
            content.push_str(&color_stroke(annotation.color));
            content.push_str(&format!("{} w 1 J 1 j ", number(annotation.stroke_width)));
            let mut points = annotation.points.iter().map(|(x, y)| {
                let pdf = space.to_pdf(PdfRect::new(*x, *y, 0.0, 0.0));
                (pdf.x - base.x, pdf.y - base.y)
            });
            if let Some((x, y)) = points.next() {
                content.push_str(&format!("{} {} m ", number(x), number(y)));
                for (x, y) in points {
                    content.push_str(&format!("{} {} l ", number(x), number(y)));
                }
                content.push_str("S ");
            }
            content.push_str("Q\n");
        }
        AnnotationKind::Text => {}
    }

    let mut dict = Dictionary::new();
    dict.set("Type", "XObject");
    dict.set("Subtype", "Form");
    dict.set(
        "BBox",
        Object::Array(vec![
            Object::Real(0.0),
            Object::Real(0.0),
            Object::Real(width),
            Object::Real(height),
        ]),
    );
    dict.set("Resources", Object::Dictionary(resources));
    Appearance {
        form: Stream::new(dict, content.into_bytes()),
        image: None,
    }
}

fn text_appearance(annotation: &Annotation, space: PageSpace) -> Appearance {
    let base = space.to_pdf(annotation.rect);
    let width = base.w.max(8.0);
    let height = base.h.max(8.0);
    let Some((image, smask)) = text_image(&annotation.text, annotation.color, width, height) else {
        let mut dict = Dictionary::new();
        dict.set("Type", "XObject");
        dict.set("Subtype", "Form");
        dict.set(
            "BBox",
            Object::Array(vec![
                Object::Real(0.0),
                Object::Real(0.0),
                Object::Real(width),
                Object::Real(height),
            ]),
        );
        return Appearance {
            form: Stream::new(dict, Vec::new()),
            image: None,
        };
    };
    let content = format!(
        "q {} 0 0 {} 0 0 cm /Im0 Do Q\n",
        number(width),
        number(height)
    );
    let mut resources = Dictionary::new();
    let mut xobjects = Dictionary::new();
    xobjects.set("Im0", Object::Null);
    resources.set("XObject", Object::Dictionary(xobjects));
    let mut dict = Dictionary::new();
    dict.set("Type", "XObject");
    dict.set("Subtype", "Form");
    dict.set(
        "BBox",
        Object::Array(vec![
            Object::Real(0.0),
            Object::Real(0.0),
            Object::Real(width),
            Object::Real(height),
        ]),
    );
    dict.set("Resources", Object::Dictionary(resources));
    Appearance {
        form: Stream::new(dict, content.into_bytes()),
        image: Some((image, smask)),
    }
}

fn text_image(
    text: &str,
    color: [f32; 3],
    width_pt: f32,
    height_pt: f32,
) -> Option<(Stream, Stream)> {
    if text.trim().is_empty() {
        return None;
    }
    let font = load_font(text)?;
    let scale = 2.0_f32;
    let font_px = 24.0_f32;
    let line_height = font_px * 1.35;
    let padding = 8.0_f32;
    let width = ((width_pt * scale).round() as usize).max(16);
    let height = ((height_pt * scale).round() as usize).max(16);
    let max_width = width as f32 - padding * 2.0;
    let lines = layout_lines(&font, text, font_px, max_width);
    let mut rgba = vec![0u8; width * height * 4];
    let [r, g, b] = color.map(|component| (component.clamp(0.0, 1.0) * 255.0) as u8);
    let mut baseline = padding + font_px;
    for line in &lines {
        if baseline > height as f32 {
            break;
        }
        let mut pen = padding;
        for ch in line.chars() {
            let (metrics, bitmap) = font.rasterize(ch, font_px);
            if metrics.width == 0 || metrics.height == 0 {
                pen += metrics.advance_width;
                continue;
            }
            let top = (baseline - metrics.ymin as f32 - metrics.height as f32).round() as i32;
            let left = (pen + metrics.xmin as f32).round() as i32;
            for row in 0..metrics.height {
                let y = top + row as i32;
                if y < 0 || y as usize >= height {
                    continue;
                }
                for col in 0..metrics.width {
                    let x = left + col as i32;
                    if x < 0 || x as usize >= width {
                        continue;
                    }
                    let coverage = bitmap[row * metrics.width + col];
                    if coverage == 0 {
                        continue;
                    }
                    let index = (y as usize * width + x as usize) * 4;
                    rgba[index] = r;
                    rgba[index + 1] = g;
                    rgba[index + 2] = b;
                    rgba[index + 3] = rgba[index + 3].max(coverage);
                }
            }
            pen += metrics.advance_width;
        }
        baseline += line_height;
    }
    let mut mask = vec![0u8; width * height];
    let mut rgb = Vec::with_capacity(width * height * 3);
    for (index, pixel) in rgba.chunks_exact(4).enumerate() {
        mask[index] = pixel[3];
        rgb.extend_from_slice(&pixel[..3]);
    }
    let image = image_stream(width, height, "DeviceRGB", rgb, 3);
    let smask = image_stream(width, height, "DeviceGray", mask, 1);
    Some((image, smask))
}

fn layout_lines(font: &Font, text: &str, px: f32, max_width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        let mut width = 0.0;
        for ch in paragraph.chars() {
            let advance = font.metrics(ch, px).advance_width;
            if width + advance > max_width && !line.is_empty() {
                lines.push(std::mem::take(&mut line));
                width = 0.0;
            }
            line.push(ch);
            width += advance;
        }
        lines.push(line);
    }
    lines
}

fn load_font(text: &str) -> Option<Font> {
    let mut database = fontdb::Database::new();
    database.load_system_fonts();
    let wants: Vec<char> = text
        .chars()
        .filter(|ch| !ch.is_whitespace() && !ch.is_control())
        .collect();
    let families = [fontdb::Family::SansSerif];
    let query = fontdb::Query {
        families: &families,
        weight: fontdb::Weight::NORMAL,
        stretch: fontdb::Stretch::Normal,
        style: fontdb::Style::Normal,
    };
    let mut candidates: Vec<fontdb::ID> = database.query(&query).into_iter().collect();
    candidates.extend(database.faces().map(|face| face.id));
    let mut fallback = None;
    for id in candidates {
        let font = database
            .with_face_data(id, |data, _| {
                Font::from_bytes(data, FontSettings::default()).ok()
            })
            .flatten();
        let Some(font) = font else {
            continue;
        };
        if wants.iter().all(|ch| font.has_glyph(*ch)) {
            return Some(font);
        }
        fallback.get_or_insert(font);
    }
    fallback
}

fn image_stream(
    width: usize,
    height: usize,
    color_space: &str,
    data: Vec<u8>,
    channels: usize,
) -> Stream {
    let mut dict = Dictionary::new();
    dict.set("Type", "XObject");
    dict.set("Subtype", "Image");
    dict.set("Width", width as i64);
    dict.set("Height", height as i64);
    dict.set("ColorSpace", color_space);
    dict.set("BitsPerComponent", 8_i64);
    dict.set("Length", data.len() as i64);
    debug_assert_eq!(data.len(), width * height * channels);
    Stream::new(dict, data)
}

fn arrow_points(annotation: &Annotation) -> ((f32, f32), (f32, f32)) {
    if annotation.points.len() >= 2 {
        return (annotation.points[0], annotation.points[1]);
    }
    let rect = annotation.rect;
    ((rect.x, rect.bottom()), (rect.right(), rect.y))
}

fn ellipse_path(rect: PdfRect) -> String {
    let k = 0.552_284_8;
    let (x, y, w, h) = (rect.x, rect.y, rect.w, rect.h);
    let (cx, cy) = (w * 0.5, h * 0.5);
    format!(
        "{} {} m {} {} {} {} {} {} c {} {} {} {} {} {} c {} {} {} {} {} {} c {} {} {} {} {} {} c h ",
        number(x + w),
        number(y + cy),
        number(x + w),
        number(y + cy + k * cy),
        number(x + cx + k * cx),
        number(y + h),
        number(x + cx),
        number(y + h),
        number(x + cx - k * cx),
        number(y + h),
        number(x),
        number(y + cy + k * cy),
        number(x),
        number(y + cy),
        number(x),
        number(y + cy - k * cy),
        number(x + cx - k * cx),
        number(y),
        number(x + cx),
        number(y),
        number(x + cx + k * cx),
        number(y),
        number(x + w),
        number(y + cy - k * cy),
        number(x + w),
        number(y + cy),
    )
}

fn color_fill(color: [f32; 3]) -> String {
    format!(
        "{} {} {} rg ",
        number(color[0]),
        number(color[1]),
        number(color[2])
    )
}

fn color_stroke(color: [f32; 3]) -> String {
    format!(
        "{} {} {} RG ",
        number(color[0]),
        number(color[1]),
        number(color[2])
    )
}

fn number(value: f32) -> String {
    if value.fract().abs() < 0.0005 {
        format!("{value:.0}")
    } else {
        format!("{value:.3}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn space() -> PageSpace {
        PageSpace::from_boxes(
            PdfRect::new(0.0, 0.0, 200.0, 100.0),
            PdfRect::new(0.0, 0.0, 200.0, 100.0),
            0,
        )
    }

    #[test]
    fn highlight_stream_contains_fill_and_alpha() {
        let mut annotation = Annotation::new(
            1,
            0,
            AnnotationKind::Highlight,
            PdfRect::new(10.0, 10.0, 40.0, 8.0),
        );
        annotation.quads = vec![annotation.rect];
        let appearance = form_xobject(&annotation, space());
        let content = String::from_utf8(appearance.form.content.clone()).unwrap();
        assert!(content.contains("/GS0 gs"));
        assert!(content.contains("re f"));
    }

    #[test]
    fn shape_and_ink_streams_use_stroke_operators() {
        let rect = Annotation::new(
            1,
            0,
            AnnotationKind::Rect,
            PdfRect::new(10.0, 10.0, 40.0, 20.0),
        );
        let content = String::from_utf8(form_xobject(&rect, space()).form.content).unwrap();
        assert!(content.contains("re S"));

        let mut ink = Annotation::new(
            2,
            0,
            AnnotationKind::Ink,
            PdfRect::new(10.0, 10.0, 40.0, 20.0),
        );
        ink.points = vec![(10.0, 10.0), (20.0, 15.0), (30.0, 20.0)];
        let content = String::from_utf8(form_xobject(&ink, space()).form.content).unwrap();
        assert!(content.contains(" m "));
        assert!(content.contains(" l "));
    }

    #[test]
    fn text_image_produces_rgb_and_mask_streams() {
        let (image, mask) = text_image("Hello", [1.0, 0.0, 0.0], 60.0, 24.0).unwrap();
        assert_eq!(
            image.dict.get(b"Subtype").unwrap().as_name().unwrap(),
            b"Image"
        );
        assert_eq!(
            mask.dict.get(b"ColorSpace").unwrap().as_name().unwrap(),
            b"DeviceGray"
        );
        assert!(!image.content.is_empty());
    }
}
