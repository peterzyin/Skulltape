//! Outlines with smooth edges, moved and turned as the overlay wants, and filled.
use ab_glyph::Font;
use ab_glyph_rasterizer::{point, Point, Rasterizer};

/// Moves a point: `x' = a x + c y + e`, `y' = b x + d y + f`.
#[derive(Debug, Clone, Copy)]
pub struct Affine(pub [f64; 6]);

impl Affine {
    pub fn at(&self, x: f64, y: f64) -> Point {
        let [a, b, c, d, e, f] = self.0;
        point((a * x + c * y + e) as f32, (b * x + d * y + f) as f32)
    }

    /// This one after `first`.
    pub fn after(&self, first: Affine) -> Affine {
        let [a, b, c, d, e, f] = self.0;
        let [g, h, i, j, k, l] = first.0;
        Affine([
            a * g + c * h,
            b * g + d * h,
            a * i + c * j,
            b * i + d * j,
            a * k + c * l + e,
            b * k + d * l + f,
        ])
    }

    /// `[a, b, c, d]` around a place that stays.
    pub fn around((x, y): (f64, f64), [a, b, c, d]: [f64; 4]) -> Affine {
        Affine([a, b, c, d, x - a * x - c * y, y - b * x - d * y])
    }
}

#[derive(Debug, Clone, Copy)]
enum Piece {
    Line([(f64, f64); 2]),
    Quad([(f64, f64); 3]),
    Cubic([(f64, f64); 4]),
}

/// Closed outlines in units. One inside another, the other way round, is a hole.
#[derive(Debug, Clone, Default)]
pub struct Path(Vec<Piece>);

impl Path {
    /// A box. The corners are upper left, upper right, lower right and lower left.
    pub fn rounded(x: f64, y: f64, w: f64, h: f64, round: [f64; 4]) -> Path {
        let (right, bottom) = (x + w, y + h);
        let r = round.map(|r| r.min(w / 2.0).min(h / 2.0).max(0.0));
        // How far the handles of a curve reach that looks like a quarter of a circle.
        let k = 1.0 - 0.552_284_749_8;
        let mut path = Path::default();
        // Each corner: where its edge begins, the corner itself, and where the next edge goes on.
        let corners = [
            ((x, y + r[0]), (x, y), (x + r[0], y)),
            ((right - r[1], y), (right, y), (right, y + r[1])),
            (
                (right, bottom - r[2]),
                (right, bottom),
                (right - r[2], bottom),
            ),
            ((x + r[3], bottom), (x, bottom), (x, bottom - r[3])),
        ];
        for (i, (from, corner, to)) in corners.into_iter().enumerate() {
            let near = |p: (f64, f64)| {
                (
                    corner.0 + (p.0 - corner.0) * k,
                    corner.1 + (p.1 - corner.1) * k,
                )
            };
            path.0.push(Piece::Cubic([from, near(from), near(to), to]));
            path.0.push(Piece::Line([to, corners[(i + 1) % 4].0]));
        }
        path
    }

    pub fn polygon(points: &[(f64, f64)]) -> Path {
        let next = points.iter().cycle().skip(1);
        Path(
            points
                .iter()
                .zip(next)
                .map(|(a, b)| Piece::Line([*a, *b]))
                .collect(),
        )
    }

    /// With `inner` cut out.
    pub fn without(mut self, inner: Path) -> Path {
        self.0.extend(inner.0.into_iter().map(|piece| match piece {
            Piece::Line([a, b]) => Piece::Line([b, a]),
            Piece::Quad([a, b, c]) => Piece::Quad([c, b, a]),
            Piece::Cubic([a, b, c, d]) => Piece::Cubic([d, c, b, a]),
        }));
        self
    }

    /// Adds a letter whose line of writing begins at `at`. `size` is the one CSS means. The answer is its width.
    pub fn letter(&mut self, font: &impl Font, c: char, at: (f64, f64), size: f64) -> f64 {
        let id = font.glyph_id(c);
        let scale = size / f64::from(font.units_per_em().unwrap_or(1000.0));
        let place = |p: Point| (at.0 + f64::from(p.x) * scale, at.1 - f64::from(p.y) * scale);
        use ab_glyph::OutlineCurve::*;
        let curves = font.outline(id).map(|o| o.curves).unwrap_or_default();
        self.0.extend(curves.into_iter().map(|curve| match curve {
            Line(a, b) => Piece::Line([a, b].map(place)),
            Quad(a, b, c) => Piece::Quad([a, b, c].map(place)),
            Cubic(a, b, c, d) => Piece::Cubic([a, b, c, d].map(place)),
        }));
        f64::from(font.h_advance_unscaled(id)) * scale
    }

    /// How much of each pixel it covers in a field of this size. It must not reach over the edge.
    pub fn cover(&self, to: Affine, width: usize, height: usize) -> Vec<f32> {
        let mut raster = Rasterizer::new(width, height);
        let at = |p: (f64, f64)| {
            let p = to.at(p.0, p.1);
            point(p.x.clamp(0.0, width as f32), p.y.clamp(0.0, height as f32))
        };
        for piece in &self.0 {
            match piece {
                Piece::Line([a, b]) => raster.draw_line(at(*a), at(*b)),
                Piece::Quad([a, b, c]) => raster.draw_quad(at(*a), at(*b), at(*c)),
                Piece::Cubic([a, b, c, d]) => raster.draw_cubic(at(*a), at(*b), at(*c), at(*d)),
            }
        }
        let mut cover = vec![0.0; width * height];
        raster.for_each_pixel(|i, c| cover[i] = c.min(1.0));
        cover
    }
}

/// A Gaussian blur; `drop` also moves it down, in pixels.
pub fn blur(field: &mut [f32], width: usize, sigma: f64, drop: f64) {
    let reach = |by: f64| (3.0 * sigma + by).ceil() as i64;
    let weights = |by: f64| -> Vec<f32> {
        let sigma = sigma.max(0.01);
        let all: Vec<f64> = (-reach(by)..=reach(by))
            .map(|i| (-(i as f64 - by).powi(2) / (2.0 * sigma * sigma)).exp())
            .collect();
        let sum: f64 = all.iter().sum();
        all.iter().map(|w| (w / sum) as f32).collect()
    };
    let height = field.len() / width;
    let across = weights(0.0);
    let half = across.len() / 2;
    let mut line = vec![0.0; width + 2 * half];
    for row in field.chunks_exact_mut(width) {
        line[half..half + width].copy_from_slice(row);
        for (x, out) in row.iter_mut().enumerate() {
            *out = line[x..].iter().zip(&across).map(|(v, w)| v * w).sum();
        }
    }
    let down = weights(drop);
    let half = down.len() as i64 / 2;
    let from = field.to_vec();
    for (y, out) in field.chunks_exact_mut(width).enumerate() {
        out.fill(0.0);
        for (i, w) in down.iter().enumerate() {
            let source = y as i64 + half - i as i64;
            if (0..height as i64).contains(&source) {
                let row = &from[source as usize * width..][..width];
                out.iter_mut().zip(row).for_each(|(o, v)| *o += v * w);
            }
        }
    }
}
