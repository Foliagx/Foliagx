use gpui::{
    AnyElement, IntoElement, ParentElement, PathBuilder, Styled, canvas, div, point, px, rgb, rgba,
};
use swiftleaf::pdf::{
    PageGeometry,
    annotations::{Annotation, AnnotationKind, PageSpace, PdfRect},
};

use crate::theme::Palette;

pub const HIGHLIGHT: [f32; 3] = [1.0, 0.82, 0.25];

/// The annotation UI (menu entry, toolbar, overlays) is hidden for now while
/// the drawing tools are being reworked. The underlying store and save path
/// stay in place so existing annotations are still preserved on save.
pub const ANNOTATIONS_ENABLED: bool = false;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AnnotationTool {
    Select,
    Highlight,
    Underline,
    Strike,
    Ink,
    Rect,
    Ellipse,
    Arrow,
    Text,
}

impl AnnotationTool {
    pub const ALL: [Self; 9] = [
        Self::Select,
        Self::Highlight,
        Self::Underline,
        Self::Strike,
        Self::Ink,
        Self::Rect,
        Self::Ellipse,
        Self::Arrow,
        Self::Text,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Select => "select",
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

    pub fn label(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Highlight => "Highlight",
            Self::Underline => "Underline",
            Self::Strike => "Strike Through",
            Self::Ink => "Scribble",
            Self::Rect => "Rectangle",
            Self::Ellipse => "Ellipse",
            Self::Arrow => "Arrow",
            Self::Text => "Text",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Select => "icons/select.svg",
            Self::Highlight => "icons/highlight.svg",
            Self::Underline => "icons/underline.svg",
            Self::Strike => "icons/strike.svg",
            Self::Ink => "icons/ink.svg",
            Self::Rect => "icons/rect.svg",
            Self::Ellipse => "icons/ellipse.svg",
            Self::Arrow => "icons/arrow.svg",
            Self::Text => "icons/text.svg",
        }
    }

    pub fn kind(self) -> Option<AnnotationKind> {
        Some(match self {
            Self::Select => return None,
            Self::Highlight => AnnotationKind::Highlight,
            Self::Underline => AnnotationKind::Underline,
            Self::Strike => AnnotationKind::Strike,
            Self::Ink => AnnotationKind::Ink,
            Self::Rect => AnnotationKind::Rect,
            Self::Ellipse => AnnotationKind::Ellipse,
            Self::Arrow => AnnotationKind::Arrow,
            Self::Text => AnnotationKind::Text,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DragMode {
    Move,
    Resize(u8),
}

#[derive(Clone)]
pub struct Drag {
    pub mode: DragMode,
    pub page: usize,
    pub anchor: (f32, f32),
    pub original: Annotation,
}

pub struct AnnotationState {
    pub tool: Option<AnnotationTool>,
    pub selected: Option<u64>,
    pub draft: Option<Annotation>,
    pub drag: Option<Drag>,
    pub color: [f32; 3],
    pub width: f32,
    pub text_anchor: Option<(usize, (f32, f32))>,
    pub autosave_epoch: u64,
    pub copy: bool,
}

impl Default for AnnotationState {
    fn default() -> Self {
        Self {
            tool: None,
            selected: None,
            draft: None,
            drag: None,
            color: HIGHLIGHT,
            width: 2.0,
            text_anchor: None,
            autosave_epoch: 0,
            copy: false,
        }
    }
}

impl AnnotationState {
    pub fn is_active(&self) -> bool {
        self.tool.is_some()
    }

    pub fn current_color(&self) -> [f32; 3] {
        if self.color == [0.0; 3] {
            HIGHLIGHT
        } else {
            self.color
        }
    }
}

pub fn color_rgba(color: [f32; 3], alpha: f32) -> gpui::Rgba {
    rgba(
        ((color[0].clamp(0.0, 1.0) * 255.0) as u32) << 24
            | ((color[1].clamp(0.0, 1.0) * 255.0) as u32) << 16
            | ((color[2].clamp(0.0, 1.0) * 255.0) as u32) << 8
            | (alpha.clamp(0.0, 1.0) * 255.0) as u32,
    )
}

fn view_rotate(rect: PdfRect, rotation: usize, width: f32, height: f32) -> PdfRect {
    let (x, y, w, h) = (rect.x, rect.y, rect.w, rect.h);
    let (x, y, w, h) = match rotation % 4 {
        1 => (y, width - x - w, h, w),
        2 => (width - x - w, height - y - h, w, h),
        3 => (height - y - h, x, h, w),
        _ => (x, y, w, h),
    };
    PdfRect::new(x, y, w, h)
}

fn view_unrotate(rect: PdfRect, rotation: usize, width: f32, height: f32) -> PdfRect {
    let (x, y, w, h) = (rect.x, rect.y, rect.w, rect.h);
    let (x, y, w, h) = match rotation % 4 {
        1 => (width - y - h, x, h, w),
        2 => (width - x - w, height - y - h, w, h),
        3 => (y, height - x - w, h, w),
        _ => (x, y, w, h),
    };
    PdfRect::new(x, y, w, h)
}

pub fn screen_rect(
    rect: PdfRect,
    space: PageSpace,
    rotation: usize,
    page: &PageGeometry,
    scale: f32,
) -> PdfRect {
    let rect = space.intrinsic(rect);
    let rect = view_rotate(rect, rotation, page.width, page.height);
    PdfRect::new(
        rect.x * scale,
        rect.y * scale,
        rect.w * scale,
        rect.h * scale,
    )
}

pub fn page_point(
    x: f32,
    y: f32,
    space: PageSpace,
    rotation: usize,
    page: &PageGeometry,
    scale: f32,
) -> (f32, f32) {
    let rect = view_unrotate(
        PdfRect::new(x / scale, y / scale, 0.0, 0.0),
        rotation,
        page.width,
        page.height,
    );
    let rect = space.from_intrinsic(rect);
    (rect.x, rect.y)
}

#[cfg(test)]
pub fn page_rect(
    rect: PdfRect,
    space: PageSpace,
    rotation: usize,
    page: &PageGeometry,
    scale: f32,
) -> PdfRect {
    let rect = view_unrotate(
        PdfRect::new(
            rect.x / scale,
            rect.y / scale,
            rect.w / scale,
            rect.h / scale,
        ),
        rotation,
        page.width,
        page.height,
    );
    space.from_intrinsic(rect)
}

pub fn normalized(rect: PdfRect) -> PdfRect {
    PdfRect::new(
        rect.x.min(rect.right()),
        rect.y.min(rect.bottom()),
        rect.w.abs(),
        rect.h.abs(),
    )
}

pub fn points_bounds(points: &[(f32, f32)]) -> PdfRect {
    let mut iter = points.iter();
    let Some(&(x0, y0)) = iter.next() else {
        return PdfRect::default();
    };
    let (mut left, mut top, mut right, mut bottom) = (x0, y0, x0, y0);
    for &(x, y) in iter {
        left = left.min(x);
        top = top.min(y);
        right = right.max(x);
        bottom = bottom.max(y);
    }
    PdfRect::new(left, top, right - left, bottom - top)
}

pub fn annotation_at(annotations: &[Annotation], x: f32, y: f32) -> Option<u64> {
    annotations
        .iter()
        .rev()
        .find(|annotation| {
            if annotation.kind.is_markup() && !annotation.quads.is_empty() {
                annotation.quads.iter().any(|quad| quad.contains(x, y))
            } else {
                annotation.rect.contains(x, y)
            }
        })
        .map(|annotation| annotation.id)
}

pub fn translate(annotation: &mut Annotation, dx: f32, dy: f32) {
    annotation.rect = annotation.rect.translate(dx, dy);
    for quad in &mut annotation.quads {
        *quad = quad.translate(dx, dy);
    }
    for point in &mut annotation.points {
        point.0 += dx;
        point.1 += dy;
    }
}

pub fn resize(annotation: &mut Annotation, corner: u8, dx: f32, dy: f32) {
    let mut rect = annotation.rect;
    match corner {
        0 => {
            rect.x += dx;
            rect.y += dy;
            rect.w -= dx;
            rect.h -= dy;
        }
        1 => {
            rect.y += dy;
            rect.w += dx;
            rect.h -= dy;
        }
        2 => {
            rect.x += dx;
            rect.w -= dx;
            rect.h += dy;
        }
        _ => {
            rect.w += dx;
            rect.h += dy;
        }
    }
    annotation.rect = normalized(rect);
}

fn handle_rects(rect: PdfRect) -> [PdfRect; 4] {
    let size = 7.0;
    [
        PdfRect::new(rect.x - size / 2.0, rect.y - size / 2.0, size, size),
        PdfRect::new(rect.right() - size / 2.0, rect.y - size / 2.0, size, size),
        PdfRect::new(rect.x - size / 2.0, rect.bottom() - size / 2.0, size, size),
        PdfRect::new(
            rect.right() - size / 2.0,
            rect.bottom() - size / 2.0,
            size,
            size,
        ),
    ]
}

pub fn handle_at(rect: PdfRect, x: f32, y: f32) -> Option<u8> {
    handle_rects(rect)
        .iter()
        .position(|handle| handle.contains(x, y))
        .map(|index| index as u8)
}

pub struct OverlayData<'a> {
    pub page: usize,
    pub space: PageSpace,
    pub rotation: usize,
    pub geometry: &'a PageGeometry,
    pub scale: f32,
    pub annotations: &'a [Annotation],
    pub draft: Option<&'a Annotation>,
    pub selected: Option<u64>,
    pub palette: Palette,
}

pub fn overlay(data: OverlayData<'_>) -> AnyElement {
    let draft_id = data.draft.map(|annotation| annotation.id);
    let annotations: Vec<Annotation> = data
        .annotations
        .iter()
        .filter(|annotation| annotation.page == data.page && Some(annotation.id) != draft_id)
        .cloned()
        .chain(
            data.draft
                .filter(|annotation| annotation.page == data.page)
                .cloned(),
        )
        .collect();
    let space = data.space;
    let rotation = data.rotation;
    let geometry = *data.geometry;
    let scale = data.scale;
    let selected = data.selected;
    let palette = data.palette;
    canvas(
        move |_, _, _| {},
        move |bounds, _, window, _| {
            let origin = bounds.origin;
            let to_px = |rect: PdfRect| {
                let screen = screen_rect(rect, space, rotation, &geometry, scale);
                (
                    origin.x + px(screen.x),
                    origin.y + px(screen.y),
                    screen.w,
                    screen.h,
                )
            };
            for annotation in &annotations {
                let color = color_rgba(annotation.color, 1.0);
                match annotation.kind {
                    AnnotationKind::Highlight => {
                        let quads = if annotation.quads.is_empty() {
                            vec![annotation.rect]
                        } else {
                            annotation.quads.clone()
                        };
                        for quad in quads {
                            let (x, y, w, h) = to_px(quad);
                            window.paint_quad(gpui::quad(
                                gpui::Bounds::new(point(x, y), gpui::size(px(w), px(h))),
                                px(0.0),
                                color_rgba(annotation.color, 0.36),
                                px(0.0),
                                gpui::transparent_black(),
                                Default::default(),
                            ));
                        }
                    }
                    AnnotationKind::Underline | AnnotationKind::Strike => {
                        let quads = if annotation.quads.is_empty() {
                            vec![annotation.rect]
                        } else {
                            annotation.quads.clone()
                        };
                        let mut builder =
                            PathBuilder::stroke(px((annotation.stroke_width * scale).max(1.0)));
                        for quad in quads {
                            let (x, y, w, h) = to_px(quad);
                            let line_y = if annotation.kind == AnnotationKind::Underline {
                                y + px(h)
                            } else {
                                y + px(h * 0.5)
                            };
                            builder.move_to(point(x, line_y));
                            builder.line_to(point(x + px(w), line_y));
                        }
                        if let Ok(path) = builder.build() {
                            window.paint_path(path, color);
                        }
                    }
                    AnnotationKind::Rect => {
                        let (x, y, w, h) = to_px(annotation.rect);
                        window.paint_quad(gpui::quad(
                            gpui::Bounds::new(point(x, y), gpui::size(px(w), px(h))),
                            px(0.0),
                            gpui::transparent_black(),
                            px((annotation.stroke_width * scale).max(1.0)),
                            color,
                            Default::default(),
                        ));
                    }
                    AnnotationKind::Ellipse => {
                        let (x, y, w, h) = to_px(annotation.rect);
                        let mut builder =
                            PathBuilder::stroke(px((annotation.stroke_width * scale).max(1.0)));
                        let k = 0.552_284_8;
                        let (cx, cy) = (w * 0.5, h * 0.5);
                        builder.move_to(point(x + px(w), y + px(cy)));
                        builder.cubic_bezier_to(
                            point(x + px(w), y + px(cy + k * cy)),
                            point(x + px(cx + k * cx), y + px(h)),
                            point(x + px(cx), y + px(h)),
                        );
                        builder.cubic_bezier_to(
                            point(x + px(cx - k * cx), y + px(h)),
                            point(x, y + px(cy + k * cy)),
                            point(x, y + px(cy)),
                        );
                        builder.cubic_bezier_to(
                            point(x, y + px(cy - k * cy)),
                            point(x + px(cx - k * cx), y),
                            point(x + px(cx), y),
                        );
                        builder.cubic_bezier_to(
                            point(x + px(cx + k * cx), y),
                            point(x + px(w), y + px(cy - k * cy)),
                            point(x + px(w), y + px(cy)),
                        );
                        if let Ok(path) = builder.build() {
                            window.paint_path(path, color);
                        }
                    }
                    AnnotationKind::Arrow => {
                        let points = arrow_points(annotation);
                        let start = to_px(PdfRect::new(points.0.0, points.0.1, 0.0, 0.0));
                        let end = to_px(PdfRect::new(points.1.0, points.1.1, 0.0, 0.0));
                        let mut builder =
                            PathBuilder::stroke(px((annotation.stroke_width * scale).max(1.0)));
                        builder.move_to(point(start.0, start.1));
                        builder.line_to(point(end.0, end.1));
                        if let Ok(path) = builder.build() {
                            window.paint_path(path, color);
                        }
                    }
                    AnnotationKind::Ink => {
                        if annotation.points.len() >= 2 {
                            let mut builder =
                                PathBuilder::stroke(px((annotation.stroke_width * scale).max(1.0)));
                            for (index, (px_, py_)) in annotation.points.iter().enumerate() {
                                let (x, y, _, _) = to_px(PdfRect::new(*px_, *py_, 0.0, 0.0));
                                if index == 0 {
                                    builder.move_to(point(x, y));
                                } else {
                                    builder.line_to(point(x, y));
                                }
                            }
                            if let Ok(path) = builder.build() {
                                window.paint_path(path, color);
                            }
                        }
                    }
                    AnnotationKind::Text => {}
                }
            }
            if let Some(id) = selected
                && let Some(annotation) = annotations.iter().find(|annotation| annotation.id == id)
            {
                let (x, y, w, h) = to_px(annotation.rect);
                window.paint_quad(gpui::quad(
                    gpui::Bounds::new(point(x, y), gpui::size(px(w), px(h))),
                    px(0.0),
                    gpui::transparent_black(),
                    px(1.0),
                    palette.accent,
                    Default::default(),
                ));
                for handle in handle_rects(annotation.rect) {
                    let (hx, hy, hw, hh) = to_px(handle);
                    window.paint_quad(gpui::quad(
                        gpui::Bounds::new(point(hx, hy), gpui::size(px(hw), px(hh))),
                        px(0.0),
                        palette.panel,
                        px(1.0),
                        palette.accent,
                        Default::default(),
                    ));
                }
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}

fn arrow_points(annotation: &Annotation) -> ((f32, f32), (f32, f32)) {
    if annotation.points.len() >= 2 {
        return (annotation.points[0], annotation.points[1]);
    }
    (
        (annotation.rect.x, annotation.rect.bottom()),
        (annotation.rect.right(), annotation.rect.y),
    )
}

pub fn text_overlay(
    page: usize,
    annotations: &[Annotation],
    draft: Option<&Annotation>,
    space: PageSpace,
    rotation: usize,
    geometry: &PageGeometry,
    scale: f32,
) -> Vec<AnyElement> {
    let draft_id = draft.map(|annotation| annotation.id);
    annotations
        .iter()
        .filter(|annotation| {
            annotation.page == page
                && annotation.kind == AnnotationKind::Text
                && Some(annotation.id) != draft_id
        })
        .chain(
            draft
                .filter(|annotation| annotation.page == page)
                .filter(|annotation| annotation.kind == AnnotationKind::Text),
        )
        .map(|annotation| {
            let rect = screen_rect(annotation.rect, space, rotation, geometry, scale);
            div()
                .absolute()
                .left(px(rect.x))
                .top(px(rect.y))
                .w(px(rect.w))
                .h(px(rect.h))
                .overflow_hidden()
                .text_size(px((12.0 * scale).clamp(6.0, 40.0)))
                .line_height(px((14.0 * scale).clamp(7.0, 46.0)))
                .text_color(rgb({
                    let color = annotation.color;
                    ((color[0] * 255.0) as u32) << 16
                        | ((color[1] * 255.0) as u32) << 8
                        | (color[2] * 255.0) as u32
                }))
                .child(annotation.text.clone())
                .into_any_element()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn space(rotate: u16) -> PageSpace {
        PageSpace::from_boxes(
            PdfRect::new(0.0, 0.0, 200.0, 100.0),
            PdfRect::new(0.0, 0.0, 200.0, 100.0),
            rotate,
        )
    }

    fn geometry() -> PageGeometry {
        PageGeometry {
            index: 0,
            width: 200.0,
            height: 100.0,
            media: PdfRect::new(0.0, 0.0, 200.0, 100.0),
            crop: PdfRect::new(0.0, 0.0, 200.0, 100.0),
            rotate: 0,
        }
    }

    #[test]
    fn screen_and_page_rect_round_trip() {
        let page = geometry();
        let crop = PdfRect::new(10.0, 20.0, 40.0, 12.0);
        for rotation in 0..4 {
            let screen = screen_rect(crop, space(0), rotation, &page, 2.0);
            let back = page_rect(screen, space(0), rotation, &page, 2.0);
            assert!((back.x - crop.x).abs() < 0.001, "rotation {rotation} x");
            assert!((back.y - crop.y).abs() < 0.001, "rotation {rotation} y");
            assert!((back.w - crop.w).abs() < 0.001, "rotation {rotation} w");
            assert!((back.h - crop.h).abs() < 0.001, "rotation {rotation} h");
        }
    }

    #[test]
    fn intrinsic_rotation_round_trips_through_screen() {
        let space = space(90);
        let page = PageGeometry {
            width: 100.0,
            height: 200.0,
            rotate: 90,
            ..geometry()
        };
        let crop = PdfRect::new(10.0, 20.0, 40.0, 12.0);
        let screen = screen_rect(crop, space, 0, &page, 1.0);
        let back = page_rect(screen, space, 0, &page, 1.0);
        assert!((back.x - crop.x).abs() < 0.001);
        assert!((back.y - crop.y).abs() < 0.001);
    }

    #[test]
    fn hit_test_prefers_topmost_and_quads() {
        let mut first = Annotation::new(
            1,
            0,
            AnnotationKind::Rect,
            PdfRect::new(0.0, 0.0, 40.0, 40.0),
        );
        first.quads.clear();
        let mut second = Annotation::new(
            2,
            0,
            AnnotationKind::Highlight,
            PdfRect::new(0.0, 0.0, 40.0, 40.0),
        );
        second.quads = vec![PdfRect::new(0.0, 0.0, 20.0, 10.0)];
        let annotations = vec![first, second];
        assert_eq!(annotation_at(&annotations, 5.0, 5.0), Some(2));
        assert_eq!(annotation_at(&annotations, 30.0, 30.0), Some(1));
        assert_eq!(annotation_at(&annotations, 80.0, 80.0), None);
    }

    #[test]
    fn translation_moves_every_geometry_field() {
        let mut annotation = Annotation::new(
            1,
            0,
            AnnotationKind::Ink,
            PdfRect::new(0.0, 0.0, 10.0, 10.0),
        );
        annotation.quads = vec![PdfRect::new(1.0, 1.0, 2.0, 2.0)];
        annotation.points = vec![(1.0, 1.0)];
        translate(&mut annotation, 5.0, -3.0);
        assert_eq!(annotation.rect, PdfRect::new(5.0, -3.0, 10.0, 10.0));
        assert_eq!(annotation.quads[0], PdfRect::new(6.0, -2.0, 2.0, 2.0));
        assert_eq!(annotation.points[0], (6.0, -2.0));
    }

    #[test]
    fn corner_handles_cover_the_rect_bounds() {
        let rect = PdfRect::new(10.0, 10.0, 100.0, 50.0);
        assert_eq!(handle_at(rect, 10.0, 10.0), Some(0));
        assert_eq!(handle_at(rect, 110.0, 10.0), Some(1));
        assert_eq!(handle_at(rect, 10.0, 60.0), Some(2));
        assert_eq!(handle_at(rect, 110.0, 60.0), Some(3));
        assert_eq!(handle_at(rect, 50.0, 30.0), None);
    }
}
