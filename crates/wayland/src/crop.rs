//! The compositor only sees an on-screen child. Keep the full model's origin
//! for input and crop the corresponding source in buffer pixels.
use anyhow::{Result, ensure};
use moeland_viewer::Viewport;

#[derive(Debug, PartialEq)]
pub struct Crop {
    pub position: [i32; 2],
    pub size: [i32; 2],
    pub source: [f64; 4],
}

impl Crop {
    pub fn new(origin: [i32; 2], work: [u32; 2], view: Viewport) -> Result<Self> {
        let buffer = view.buffer(u32::MAX)?;
        let position = origin.map(|v| v.max(0));
        let mut size = [0; 2];
        let mut source = [0.; 4];
        for i in 0..2 {
            let logical = view.logical[i] as i32;
            let offset = position[i] - origin[i];
            size[i] = (logical - offset).min(work[i] as i32 - position[i]);
            ensure!(size[i] > 0, "model surface outside work area");
            // wp_viewport uses 24.8 fixed point. Round both endpoints, so
            // even at fractional scale their sum never exceeds the buffer.
            let pixel =
                |v: i32| (v as f64 * buffer[i] as f64 * 256. / logical as f64).round() / 256.;
            source[i] = pixel(offset);
            source[i + 2] = pixel(offset + size[i]) - source[i];
        }
        Ok(Self {
            position,
            size,
            source,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bottom_edge_shows_only_the_top_of_the_buffer() {
        let view = Viewport {
            logical: [420, 600],
            scale: 1.,
        };
        let crop = Crop::new([430, 472], [1280, 720], view).unwrap();
        assert_eq!(crop.position, [430, 472]);
        assert_eq!(crop.size, [420, 248]);
        assert_eq!(crop.source, [0., 0., 420., 248.]);
    }

    #[test]
    fn top_left_crop_reaches_the_rounded_buffer_edge_at_fractional_scale() {
        let view = Viewport {
            logical: [462, 660],
            scale: 1.25,
        };
        let crop = Crop::new([-171, -204], [1536, 1152], view).unwrap();
        assert_eq!(crop.position, [0, 0]);
        assert_eq!(crop.size, [291, 456]);
        let [x, y, w, h] = crop.source;
        assert!((x - 171. * 578. / 462.).abs() <= 1. / 512.);
        assert_eq!([x + w, y + h], [578., 825.]);
        assert_eq!(y, 255.);
    }
}
