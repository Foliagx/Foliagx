use std::path::Path;

const SIZES: [u32; 8] = [16, 24, 32, 48, 64, 128, 256, 512];

fn straight_rgba(premultiplied: &[u8]) -> Vec<u8> {
    premultiplied
        .chunks_exact(4)
        .flat_map(|pixel| {
            let (r, g, b, a) = (
                pixel[0] as u32,
                pixel[1] as u32,
                pixel[2] as u32,
                pixel[3] as u32,
            );
            if a == 0 {
                [0u8, 0, 0, 0]
            } else {
                let channel = |c: u32| ((c * 255 + a / 2).checked_div(a).unwrap_or(255)).min(255);
                [
                    channel(r) as u8,
                    channel(g) as u8,
                    channel(b) as u8,
                    a as u8,
                ]
            }
        })
        .collect()
}

fn main() {
    let svg_path = Path::new("assets/icon.svg");
    let ico_path = Path::new("assets/icon.ico");
    let svg = std::fs::read_to_string(svg_path).expect("read assets/icon.svg");
    let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default())
        .expect("parse assets/icon.svg");

    let mut frames = Vec::new();
    let base = tree.size().width().max(1.0);
    for &size in &SIZES {
        let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size).expect("allocate pixmap");
        let scale = size as f32 / base;
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::from_scale(scale, scale),
            &mut pixmap.as_mut(),
        );
        let pixels = straight_rgba(pixmap.data());
        frames.push(
            image::codecs::ico::IcoFrame::as_png(
                &pixels,
                size,
                size,
                image::ExtendedColorType::Rgba8,
            )
            .expect("encode icon frame"),
        );
    }

    image::codecs::ico::IcoEncoder::new(
        std::fs::File::create(ico_path).expect("create assets/icon.ico"),
    )
    .encode_images(&frames)
    .expect("write assets/icon.ico");
    println!("wrote {}", ico_path.display());
}
