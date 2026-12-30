//! As much of SVG as logos need: filled paths, with nothing but straight lines once they are here.

use std::f64::consts::TAU;

type Point = (f64, f64);

pub struct Shape {
    /// The digit of `$1` to `$9`
    pub color: char,
    is_even_odd: bool,
    /// How far the edges are moved out, for lines that are too thin for letters
    grow: f64,
    polygons: Vec<Vec<Point>>,
}

pub struct Svg {
    pub shapes: Vec<Shape>,
    start: Point,
    end: Point,
}

impl Svg {
    /// The color of a path is in its `data-color`
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut shapes = Vec::new();
        for tag in text.split("<path").skip(1) {
            let tag = tag.split_once('>').ok_or("a tag without an end")?.0;
            let attribute = |name: &str| {
                let start = tag.find(&format!(" {name}=\""))? + name.len() + 3;
                tag[start..].split('"').next()
            };
            shapes.push(Shape {
                color: attribute("data-color")
                    .and_then(|color| color.chars().next())
                    .unwrap_or('1'),
                grow: attribute("data-grow")
                    .and_then(|grow| grow.parse().ok())
                    .unwrap_or(0.0),
                is_even_odd: attribute("fill-rule") == Some("evenodd"),
                polygons: Path::new(attribute("d").ok_or("no path")?).polygons()?,
            });
        }
        let points = || {
            shapes
                .iter()
                .flat_map(|shape| shape.polygons.iter().flatten())
        };
        let edge = |of: fn(&Point) -> f64, pick: fn(f64, f64) -> f64| {
            points().map(of).reduce(pick).ok_or("nothing to see")
        };
        Ok(Self {
            start: (edge(|p| p.0, f64::min)?, edge(|p| p.1, f64::min)?),
            end: (edge(|p| p.0, f64::max)?, edge(|p| p.1, f64::max)?),
            shapes,
        })
    }

    pub fn width(&self) -> f64 {
        self.end.0 - self.start.0
    }

    pub fn height(&self) -> f64 {
        self.end.1 - self.start.1
    }

    /// How much of every pixel is inside of the shape, where the picture has that many of them.
    /// `margin` is how many rows are empty, half of them above it
    pub fn cover(&self, shape: &Shape, size: (usize, usize), margin: f64) -> Vec<f64> {
        let mut pixels = self.cover_moved(shape, size, margin, (0.0, 0.0));
        if shape.grow > 0.0 {
            for step in 0..12 {
                let (sin, cos) = (f64::from(step) / 12.0 * TAU).sin_cos();
                let by = (cos * shape.grow, sin * shape.grow);
                let moved = self.cover_moved(shape, size, margin, by);
                for (pixel, moved) in pixels.iter_mut().zip(moved) {
                    *pixel = pixel.max(moved);
                }
            }
        }
        pixels
    }

    fn cover_moved(
        &self,
        shape: &Shape,
        (width, height): (usize, usize),
        margin: f64,
        by: Point,
    ) -> Vec<f64> {
        const LINES: usize = 4;
        let scale_x = self.width() / width as f64;
        let scale_y = self.height() / (height as f64 - margin);
        let left = self.start.0 - by.0;
        let top = self.start.1 - by.1 - margin / 2.0 * scale_y;
        let mut pixels = vec![0.0; width * height];
        for line in 0..height * LINES {
            let y = top + (line as f64 + 0.5) / LINES as f64 * scale_y;
            let mut crossings = Vec::new();
            for polygon in &shape.polygons {
                let next = polygon.iter().cycle().skip(1);
                for (a, b) in polygon.iter().zip(next) {
                    if (a.1 <= y) != (b.1 <= y) {
                        let x = a.0 + (y - a.1) * (b.0 - a.0) / (b.1 - a.1);
                        let direction = if b.1 > a.1 { 1 } else { -1 };
                        crossings.push(((x - left) / scale_x, direction));
                    }
                }
            }
            crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut winding = 0;
            for pair in crossings.windows(2) {
                winding += pair[0].1;
                let is_inside = if shape.is_even_odd {
                    winding % 2 != 0
                } else {
                    winding != 0
                };
                let (from, to) = (pair[0].0.max(0.0), pair[1].0.min(width as f64));
                if !is_inside || to <= from {
                    continue;
                }
                for x in from as usize..(to.ceil() as usize).min(width) {
                    let share = to.min(x as f64 + 1.0) - from.max(x as f64);
                    pixels[line / LINES * width + x] += share / LINES as f64;
                }
            }
        }
        pixels
    }
}

struct Path<'a> {
    rest: &'a str,
}

impl<'a> Path<'a> {
    fn new(rest: &'a str) -> Self {
        Self { rest }
    }

    fn skip_separators(&mut self) {
        let is_separator = |chr: char| chr == ',' || chr.is_ascii_whitespace();
        self.rest = self.rest.trim_start_matches(is_separator);
    }

    /// Numbers follow each other without anything in between if it is clear where they end
    fn number(&mut self) -> Result<f64, String> {
        self.skip_separators();
        let (mut has_dot, mut last) = (false, ' ');
        let end = self
            .rest
            .find(|chr: char| {
                let goes_on = match chr {
                    '0'..='9' => true,
                    '-' | '+' => last == ' ' || last == 'e',
                    '.' => !std::mem::replace(&mut has_dot, true),
                    'e' => true,
                    _ => false,
                };
                last = chr;
                !goes_on
            })
            .unwrap_or(self.rest.len());
        let (number, rest) = self.rest.split_at(end);
        self.rest = rest;
        number
            .parse()
            .map_err(|_| format!("not a number: {number:?}"))
    }

    /// A single digit, even if there is another one after it
    fn flag(&mut self) -> Result<bool, String> {
        self.skip_separators();
        let flag = self.rest.chars().next().filter(|flag| "01".contains(*flag));
        let flag = flag.ok_or("not a flag")?;
        self.rest = &self.rest[1..];
        Ok(flag == '1')
    }

    fn polygons(mut self) -> Result<Vec<Vec<Point>>, String> {
        let mut polygons: Vec<Vec<Point>> = Vec::new();
        let (mut at, mut start): (Point, Point) = ((0.0, 0.0), (0.0, 0.0));
        let mut command = 'M';
        // the last control point, for curves that go on from it
        let mut control: Option<(char, Point)> = None;
        let mut needs_start = true;
        loop {
            self.skip_separators();
            let Some(first) = self.rest.chars().next() else {
                break;
            };
            if first.is_ascii_alphabetic() {
                command = first;
                self.rest = &self.rest[1..];
            }
            let origin = if command.is_ascii_lowercase() {
                at
            } else {
                (0.0, 0.0)
            };
            let kind = command.to_ascii_uppercase();
            let mirrored = |curve: char, at: Point| match control {
                Some((kind, control)) if kind == curve => {
                    (2.0 * at.0 - control.0, 2.0 * at.1 - control.1)
                }
                _ => at,
            };
            let (cubic, quadratic) = (mirrored('C', at), mirrored('Q', at));
            let mut next_control = None;
            let point = |path: &mut Self| -> Result<Point, String> {
                Ok((origin.0 + path.number()?, origin.1 + path.number()?))
            };
            let mut points = Vec::new();
            match kind {
                'Z' => {
                    at = start;
                    needs_start = true;
                    control = None;
                    // there is nothing to repeat
                    command = ' ';
                    continue;
                }
                'M' => {
                    start = point(&mut self)?;
                    at = start;
                    needs_start = true;
                    control = None;
                    command = if command == 'm' { 'l' } else { 'L' };
                    continue;
                }
                'L' => points.push(point(&mut self)?),
                'H' => points.push((origin.0 + self.number()?, at.1)),
                'V' => points.push((at.0, origin.1 + self.number()?)),
                'C' | 'S' => {
                    let a = if kind == 'C' {
                        point(&mut self)?
                    } else {
                        cubic
                    };
                    let (b, end) = (point(&mut self)?, point(&mut self)?);
                    points.extend((1..=16).map(|step| {
                        let t = f64::from(step) / 16.0;
                        let u = 1.0 - t;
                        let mix = |p: f64, a: f64, b: f64, end: f64| {
                            u * u * u * p
                                + 3.0 * u * u * t * a
                                + 3.0 * u * t * t * b
                                + t * t * t * end
                        };
                        (mix(at.0, a.0, b.0, end.0), mix(at.1, a.1, b.1, end.1))
                    }));
                    next_control = Some(('C', b));
                }
                'Q' | 'T' => {
                    let a = if kind == 'Q' {
                        point(&mut self)?
                    } else {
                        quadratic
                    };
                    let end = point(&mut self)?;
                    points.extend((1..=16).map(|step| {
                        let t = f64::from(step) / 16.0;
                        let u = 1.0 - t;
                        let mix =
                            |p: f64, a: f64, end: f64| u * u * p + 2.0 * u * t * a + t * t * end;
                        (mix(at.0, a.0, end.0), mix(at.1, a.1, end.1))
                    }));
                    next_control = Some(('Q', a));
                }
                'A' => {
                    let radius = (self.number()?.abs(), self.number()?.abs());
                    let angle = self.number()?.to_radians();
                    let (is_large, is_clockwise) = (self.flag()?, self.flag()?);
                    let end = point(&mut self)?;
                    points = arc(at, end, radius, angle, is_large, is_clockwise);
                }
                _ => return Err(format!("unknown command: {command}")),
            }
            if std::mem::take(&mut needs_start) {
                start = at;
                polygons.push(vec![at]);
            }
            at = *points.last().unwrap_or(&at);
            control = next_control;
            polygons.last_mut().ok_or("no start")?.extend(points);
        }
        Ok(polygons)
    }
}

/// Reference: https://www.w3.org/TR/SVG11/implnote.html#ArcConversionEndpointToCenter
fn arc(
    at: Point,
    end: Point,
    (mut rx, mut ry): (f64, f64),
    angle: f64,
    is_large: bool,
    is_clockwise: bool,
) -> Vec<Point> {
    if rx == 0.0 || ry == 0.0 || at == end {
        return vec![end];
    }
    let (sin, cos) = angle.sin_cos();
    let (dx, dy) = ((at.0 - end.0) / 2.0, (at.1 - end.1) / 2.0);
    let (x, y) = (cos * dx + sin * dy, cos * dy - sin * dx);
    let too_small = ((x / rx).powi(2) + (y / ry).powi(2)).sqrt().max(1.0);
    rx *= too_small;
    ry *= too_small;
    let below = (rx * y).powi(2) + (ry * x).powi(2);
    let factor = (((rx * ry).powi(2) - below).max(0.0) / below).sqrt();
    let factor = if is_large == is_clockwise {
        -factor
    } else {
        factor
    };
    let (cx, cy) = (factor * rx * y / ry, -factor * ry * x / rx);
    let from = ((y - cy) / ry).atan2((x - cx) / rx);
    let mut turn = ((-y - cy) / ry).atan2((-x - cx) / rx) - from;
    if is_clockwise && turn < 0.0 {
        turn += TAU;
    } else if !is_clockwise && turn > 0.0 {
        turn -= TAU;
    }
    let center = ((at.0 + end.0) / 2.0, (at.1 + end.1) / 2.0);
    (1..=24)
        .map(|step| {
            let (sin_t, cos_t) = (from + turn * f64::from(step) / 24.0).sin_cos();
            let (x, y) = (rx * cos_t + cx, ry * sin_t + cy);
            (cos * x - sin * y + center.0, sin * x + cos * y + center.1)
        })
        .collect()
}
