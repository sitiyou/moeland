//! Cubism motion3 curves. Decode the variable-length segments once at load time.
use anyhow::{Result, bail, ensure};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Motion {
    pub version: u32,
    pub meta: Meta,
    pub curves: Vec<Curve>,
    pub fade_in_time: Option<f32>,
    pub fade_out_time: Option<f32>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Meta {
    pub duration: f32,
    #[serde(rename = "Loop")]
    pub looping: bool,
    pub curve_count: usize,
}
#[derive(Deserialize)]
pub(crate) enum Target {
    Parameter,
    PartOpacity,
    Model,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Curve {
    pub id: String,
    pub target: Target,
    pub fade_in_time: Option<f32>,
    pub fade_out_time: Option<f32>,
    #[serde(deserialize_with = "segments")]
    pub segments: Track,
}
type Point = [f32; 2];
enum Shape {
    Linear,
    Cubic(Point, Point),
    Hold,
    Jump,
}
struct Segment {
    end: Point,
    shape: Shape,
}
pub(crate) struct Track {
    start: Point,
    segments: Vec<Segment>,
}
fn segments<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Track, D::Error> {
    Track::decode(&Vec::<f32>::deserialize(d)?).map_err(serde::de::Error::custom)
}
impl Track {
    fn decode(mut s: &[f32]) -> Result<Self> {
        ensure!(s.iter().all(|x| x.is_finite()), "non-finite keyframe");
        let Some((&start, rest)) = s.split_first_chunk::<2>() else {
            bail!("missing initial point")
        };
        s = rest;
        let mut segments = vec![];
        let mut previous = start[0];
        while !s.is_empty() {
            let (shape, end, rest) = match *s {
                [0., x, y, ref rest @ ..] => (Shape::Linear, [x, y], rest),
                [1., a, b, c, d, x, y, ref rest @ ..] => {
                    (Shape::Cubic([a, b], [c, d]), [x, y], rest)
                }
                [2., x, y, ref rest @ ..] => (Shape::Hold, [x, y], rest),
                [3., x, y, ref rest @ ..] => (Shape::Jump, [x, y], rest),
                _ => bail!("invalid or truncated motion segment"),
            };
            ensure!(end[0] >= previous, "keyframe time went backwards");
            previous = end[0];
            segments.push(Segment { shape, end });
            s = rest;
        }
        Ok(Self { start, segments })
    }

    pub fn sample(&self, t: f32) -> f32 {
        if t < self.start[0] {
            return self.start[1];
        }
        let i = self.segments.partition_point(|s| s.end[0] <= t);
        let a = if i == 0 {
            self.start
        } else {
            self.segments[i - 1].end
        };
        let Some(seg) = self.segments.get(i) else {
            return a[1];
        };
        let b = seg.end;
        match seg.shape {
            Shape::Hold => a[1],
            Shape::Jump => b[1],
            Shape::Linear => a[1] + (b[1] - a[1]) * (t - a[0]) / (b[0] - a[0]),
            Shape::Cubic(p, q) => {
                let eval = |i: usize, u: f32| {
                    let v = 1. - u;
                    v * v * v * a[i]
                        + 3. * u * v * v * p[i]
                        + 3. * u * u * v * q[i]
                        + u * u * u * b[i]
                };
                let (mut l, mut r) = (0., 1.);
                for _ in 0..20 {
                    let m = (l + r) * 0.5;
                    if eval(0, m) < t { l = m } else { r = m }
                }
                eval(1, (l + r) * 0.5)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn segment_boundaries() {
        let t = Track::decode(&[0., 0., 0., 1., 1., 2., 2., 2., 3., 3., 3.]).unwrap();
        for (x, y) in [(-1., 0.), (0.5, 0.5), (1.75, 1.), (2., 3.), (4., 3.)] {
            assert_eq!(t.sample(x), y)
        }
        let t = Track::decode(&[0., 0., 1., 0., 0., 0., 1., 1., 1.]).unwrap();
        assert!((t.sample(0.125) - 0.5).abs() < 1e-5);
        for s in [
            &[1., 0., 0., 0., 1.][..],
            &[0., 1., 1., 0.],
            &[0., 1., 4., 1., 1.],
        ] {
            assert!(Track::decode(s).is_err())
        }
    }
}
