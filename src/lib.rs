// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]
//! Vector draw layer: shapes with geometry queries, transforms, and
//! SVG export. Draw-order is painter's order (index 0 = bottom).

/// 2-D point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// Axis-aligned bounding box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub min: Point,
    pub max: Point,
}

impl Bounds {
    fn include(&mut self, p: Point) {
        self.min.x = self.min.x.min(p.x);
        self.min.y = self.min.y.min(p.y);
        self.max.x = self.max.x.max(p.x);
        self.max.y = self.max.y.max(p.y);
    }

    fn include_bounds(&mut self, b: Bounds) {
        self.include(b.min);
        self.include(b.max);
    }

    /// Area; zero for empty/inverted boxes.
    pub fn area(&self) -> f64 {
        (self.max.x - self.min.x).max(0.0) * (self.max.y - self.min.y).max(0.0)
    }
}

/// Shape primitives supported by the draw layer.
#[derive(Debug, Clone, PartialEq)]
pub enum ShapePrimitive {
    /// Rectangle with top-left corner at origin offset.
    Rectangle {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
    /// Circle centered at (cx, cy).
    Circle { cx: f64, cy: f64, radius: f64 },
    /// Line segment.
    Line { x1: f64, y1: f64, x2: f64, y2: f64 },
    /// Polygon (closed).
    Polygon { points: Vec<Point> },
}

impl ShapePrimitive {
    /// Axis-aligned bounding box.
    pub fn bounds(&self) -> Option<Bounds> {
        match self {
            ShapePrimitive::Rectangle {
                x,
                y,
                width,
                height,
            } => {
                let (x2, y2) = (*x + *width, *y + *height);
                Some(Bounds {
                    min: Point {
                        x: x.min(x2),
                        y: y.min(y2),
                    },
                    max: Point {
                        x: x.max(x2),
                        y: y.max(y2),
                    },
                })
            }
            ShapePrimitive::Circle { cx, cy, radius } => {
                let r = radius.abs();
                Some(Bounds {
                    min: Point {
                        x: cx - r,
                        y: cy - r,
                    },
                    max: Point {
                        x: cx + r,
                        y: cy + r,
                    },
                })
            }
            ShapePrimitive::Line { x1, y1, x2, y2 } => {
                let mut b = Bounds {
                    min: Point {
                        x: f64::INFINITY,
                        y: f64::INFINITY,
                    },
                    max: Point {
                        x: f64::NEG_INFINITY,
                        y: f64::NEG_INFINITY,
                    },
                };
                b.include(Point { x: *x1, y: *y1 });
                b.include(Point { x: *x2, y: *y2 });
                Some(b)
            }
            ShapePrimitive::Polygon { points } => {
                let mut b = Bounds {
                    min: Point {
                        x: f64::INFINITY,
                        y: f64::INFINITY,
                    },
                    max: Point {
                        x: f64::NEG_INFINITY,
                        y: f64::NEG_INFINITY,
                    },
                };
                for p in points {
                    b.include(*p);
                }
                if points.is_empty() {
                    None
                } else {
                    Some(b)
                }
            }
        }
    }

    /// Point-in-shape test (boundary counts as inside for filled
    /// shapes; lines use a small epsilon distance).
    pub fn contains(&self, p: Point) -> bool {
        const EPS: f64 = 1e-9;
        match self {
            ShapePrimitive::Rectangle {
                x,
                y,
                width,
                height,
            } => {
                let (x2, y2) = (*x + *width, *y + *height);
                p.x >= x.min(x2) - EPS
                    && p.x <= x.max(x2) + EPS
                    && p.y >= y.min(y2) - EPS
                    && p.y <= y.max(y2) + EPS
            }
            ShapePrimitive::Circle { cx, cy, radius } => {
                let dx = p.x - cx;
                let dy = p.y - cy;
                dx * dx + dy * dy <= radius * radius + EPS
            }
            ShapePrimitive::Line { x1, y1, x2, y2 } => {
                // distance point→segment <= EPS
                let (px, py) = (p.x - x1, p.y - y1);
                let (dx, dy) = (x2 - x1, y2 - y1);
                let len2 = dx * dx + dy * dy;
                let t = if len2 > 0.0 {
                    ((px * dx + py * dy) / len2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let cx = x1 + t * dx - p.x;
                let cy = y1 + t * dy - p.y;
                cx * cx + cy * cy <= EPS * EPS.max(1.0)
            }
            ShapePrimitive::Polygon { points } => {
                // ray casting, even-odd rule
                if points.len() < 3 {
                    return false;
                }
                let mut inside = false;
                let n = points.len();
                for i in 0..n {
                    let a = points[i];
                    let b = points[(i + 1) % n];
                    let crosses = (a.y > p.y) != (b.y > p.y);
                    if crosses {
                        let xint = a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y);
                        if p.x < xint {
                            inside = !inside;
                        }
                    }
                }
                inside
            }
        }
    }

    /// Translate by (dx, dy).
    pub fn translate(&mut self, dx: f64, dy: f64) {
        match self {
            ShapePrimitive::Rectangle { x, y, .. } => {
                *x += dx;
                *y += dy;
            }
            ShapePrimitive::Circle { cx, cy, .. } => {
                *cx += dx;
                *cy += dy;
            }
            ShapePrimitive::Line { x1, y1, x2, y2 } => {
                *x1 += dx;
                *y1 += dy;
                *x2 += dx;
                *y2 += dy;
            }
            ShapePrimitive::Polygon { points } => {
                for p in points.iter_mut() {
                    p.x += dx;
                    p.y += dy;
                }
            }
        }
    }

    /// SVG element for this shape (unitless user coords).
    pub fn to_svg(&self) -> String {
        match self {
            ShapePrimitive::Rectangle {
                x,
                y,
                width,
                height,
            } => {
                format!("<rect x=\"{x}\" y=\"{y}\" width=\"{width}\" height=\"{height}\"/>")
            }
            ShapePrimitive::Circle { cx, cy, radius } => {
                format!("<circle cx=\"{cx}\" cy=\"{cy}\" r=\"{radius}\"/>")
            }
            ShapePrimitive::Line { x1, y1, x2, y2 } => {
                format!("<line x1=\"{x1}\" y1=\"{y1}\" x2=\"{x2}\" y2=\"{y2}\"/>")
            }
            ShapePrimitive::Polygon { points } => {
                let pts: Vec<String> = points.iter().map(|p| format!("{},{}", p.x, p.y)).collect();
                format!("<polygon points=\"{}\"/>", pts.join(" "))
            }
        }
    }
}

/// A named layer of shapes.
pub struct DrawLayer {
    pub name: String,
    pub shapes: Vec<ShapePrimitive>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DrawError {
    EmptyName,
    EmptyLayer(String),
}

impl std::fmt::Display for DrawError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DrawError::EmptyName => write!(f, "layer name must not be empty"),
            DrawError::EmptyLayer(x) => write!(f, "layer not found: {x}"),
        }
    }
}
impl std::error::Error for DrawError {}

impl DrawLayer {
    pub fn new(name: impl Into<String>) -> Result<Self, DrawError> {
        let name = name.into();
        if name.is_empty() {
            return Err(DrawError::EmptyName);
        }
        Ok(Self {
            name,
            shapes: Vec::new(),
        })
    }

    pub fn add_shape(&mut self, shape: ShapePrimitive) {
        self.shapes.push(shape);
    }

    /// Remove shape at index (None if out of range).
    pub fn remove_shape(&mut self, index: usize) -> Option<ShapePrimitive> {
        if index < self.shapes.len() {
            Some(self.shapes.remove(index))
        } else {
            None
        }
    }

    /// Topmost shape containing `p` (searched back-to-front).
    pub fn hit_test(&self, p: Point) -> Option<usize> {
        self.shapes.iter().rposition(|s| s.contains(p))
    }

    /// Union bounds of all shapes.
    pub fn bounds(&self) -> Option<Bounds> {
        let mut b: Option<Bounds> = None;
        for s in &self.shapes {
            if let Some(sb) = s.bounds() {
                b = Some(match b {
                    None => sb,
                    Some(mut acc) => {
                        acc.include_bounds(sb);
                        acc
                    }
                });
            }
        }
        b
    }

    /// Translate every shape.
    pub fn translate(&mut self, dx: f64, dy: f64) {
        for s in &mut self.shapes {
            s.translate(dx, dy);
        }
    }

    /// SVG document for the layer.
    pub fn to_svg(&self) -> String {
        let b = self.bounds();
        let (w, h, vb) = match b {
            Some(bb) => (
                bb.max.x - bb.min.x,
                bb.max.y - bb.min.y,
                format!(
                    "{} {} {} {}",
                    bb.min.x,
                    bb.min.y,
                    bb.max.x - bb.min.x,
                    bb.max.y - bb.min.y
                ),
            ),
            None => (0.0, 0.0, "0 0 0 0".to_string()),
        };
        let mut out = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"{vb}\">\n"
        );
        for s in &self.shapes {
            out.push_str(&format!("  {}\n", s.to_svg()));
        }
        out.push_str("</svg>\n");
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_contains_and_bounds() {
        let r = ShapePrimitive::Rectangle {
            x: 10.0,
            y: 20.0,
            width: 30.0,
            height: 40.0,
        };
        assert!(r.contains(Point { x: 25.0, y: 40.0 }));
        assert!(!r.contains(Point { x: 5.0, y: 40.0 }));
        let b = r.bounds().unwrap();
        assert_eq!(b.min, Point { x: 10.0, y: 20.0 });
        assert_eq!(b.max, Point { x: 40.0, y: 60.0 });
        assert_eq!(b.area(), 1200.0);
    }

    #[test]
    fn negative_rect_bounds_normalizes() {
        let r = ShapePrimitive::Rectangle {
            x: 40.0,
            y: 60.0,
            width: -30.0,
            height: -40.0,
        };
        let b = r.bounds().unwrap();
        assert_eq!(b.min, Point { x: 10.0, y: 20.0 });
        assert_eq!(b.max, Point { x: 40.0, y: 60.0 });
        assert!(r.contains(Point { x: 25.0, y: 40.0 }));
    }

    #[test]
    fn circle_contains() {
        let c = ShapePrimitive::Circle {
            cx: 0.0,
            cy: 0.0,
            radius: 5.0,
        };
        assert!(c.contains(Point { x: 3.0, y: 4.0 }));
        assert!(!c.contains(Point { x: 4.0, y: 4.0 }));
    }

    #[test]
    fn line_distance() {
        let l = ShapePrimitive::Line {
            x1: 0.0,
            y1: 0.0,
            x2: 10.0,
            y2: 0.0,
        };
        assert!(l.contains(Point { x: 5.0, y: 0.0 }));
        // beyond the endpoint: nearest point is (10,0), distance 2 → outside
        assert!(!l.contains(Point { x: 12.0, y: 0.0 }));
        assert!(!l.contains(Point { x: 5.0, y: 1.0 }));
    }

    #[test]
    fn polygon_ray_cast() {
        let tri = ShapePrimitive::Polygon {
            points: vec![
                Point { x: 0.0, y: 0.0 },
                Point { x: 10.0, y: 0.0 },
                Point { x: 0.0, y: 10.0 },
            ],
        };
        assert!(tri.contains(Point { x: 2.0, y: 2.0 }));
        assert!(!tri.contains(Point { x: 8.0, y: 8.0 }));
        assert_eq!(tri.bounds().unwrap().area(), 100.0);
    }

    #[test]
    fn hit_test_topmost() {
        let mut layer = DrawLayer::new("l1").unwrap();
        layer.add_shape(ShapePrimitive::Rectangle {
            x: 0.0,
            y: 0.0,
            width: 10.0,
            height: 10.0,
        });
        layer.add_shape(ShapePrimitive::Circle {
            cx: 5.0,
            cy: 5.0,
            radius: 3.0,
        });
        // point inside both → circle (index 1) wins
        assert_eq!(layer.hit_test(Point { x: 5.0, y: 5.0 }), Some(1));
        // outside circle, inside rect → rect
        assert_eq!(layer.hit_test(Point { x: 1.0, y: 1.0 }), Some(0));
        assert_eq!(layer.hit_test(Point { x: 50.0, y: 50.0 }), None);
    }

    #[test]
    fn translate_moves_shapes() {
        let mut layer = DrawLayer::new("l").unwrap();
        layer.add_shape(ShapePrimitive::Circle {
            cx: 1.0,
            cy: 2.0,
            radius: 1.0,
        });
        layer.translate(10.0, -5.0);
        let b = layer.bounds().unwrap();
        assert_eq!(b.min, Point { x: 10.0, y: -4.0 });
    }

    #[test]
    fn svg_export() {
        let mut layer = DrawLayer::new("svg").unwrap();
        layer.add_shape(ShapePrimitive::Rectangle {
            x: 0.0,
            y: 0.0,
            width: 10.0,
            height: 10.0,
        });
        let svg = layer.to_svg();
        assert!(svg.contains("<svg"));
        assert!(svg.contains("<rect"));
        assert!(svg.contains("viewBox=\"0 0 10 10\""));
        assert!(DrawLayer::new("").is_err());
        assert_eq!(layer.remove_shape(5), None);
        assert!(layer.remove_shape(0).is_some());
    }
}
