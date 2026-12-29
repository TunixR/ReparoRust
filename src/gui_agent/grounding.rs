use super::observation::Size;
use crate::models::CoordinateSpace;

const QWEN_FACTOR: f64 = 28.0;
const QWEN_FEWEST_PIXELS: f64 = 100.0 * QWEN_FACTOR * QWEN_FACTOR;
const QWEN_MOST_PIXELS: f64 = 16384.0 * QWEN_FACTOR * QWEN_FACTOR;

#[derive(Clone, Copy)]
pub struct Grounding {
    space: Size,
    image: Size,
}

impl Grounding {
    pub fn new(space: CoordinateSpace, image: Size) -> Self {
        let space = match space {
            CoordinateSpace::ScreenshotPixels => image,
            CoordinateSpace::Qwen25Resized => resized_by_qwen(image),
            CoordinateSpace::Normalized1000 => Size {
                width: 1000,
                height: 1000,
            },
        };
        Self { space, image }
    }

    pub fn pixel(&self, x: f64, y: f64) -> Result<(u32, u32), String> {
        let Size { width, height } = self.space;
        let inside =
            (0.0..=f64::from(width)).contains(&x) && (0.0..=f64::from(height)).contains(&y);
        if !inside {
            return Err(format!(
                "the point ({x}, {y}) is outside the {width}x{height} space"
            ));
        }
        Ok((
            along(x, width, self.image.width),
            along(y, height, self.image.height),
        ))
    }

    pub fn describe(&self) -> String {
        let Size { width, height } = self.space;
        format!(
            "Give each point in a {width}x{height} space: x from 0 to {width} (left to right), \
             y from 0 to {height} (top to bottom)."
        )
    }
}

fn along(position: f64, space: u32, image: u32) -> u32 {
    let pixel = position * f64::from(image) / f64::from(space);
    (pixel as u32).min(image - 1)
}

fn resized_by_qwen(image: Size) -> Size {
    let (width, height) = (f64::from(image.width), f64::from(image.height));
    let nearest =
        |side: f64| ((side / QWEN_FACTOR).round_ties_even() * QWEN_FACTOR).max(QWEN_FACTOR);
    let resized = nearest(width) * nearest(height);
    let (width, height) = if resized > QWEN_MOST_PIXELS {
        let shrink = (width * height / QWEN_MOST_PIXELS).sqrt();
        let fit = |side: f64| (side / shrink / QWEN_FACTOR).floor() * QWEN_FACTOR;
        (fit(width), fit(height))
    } else if resized < QWEN_FEWEST_PIXELS {
        let grow = (QWEN_FEWEST_PIXELS / (width * height)).sqrt();
        let fit = |side: f64| (side * grow / QWEN_FACTOR).ceil() * QWEN_FACTOR;
        (fit(width), fit(height))
    } else {
        (nearest(width), nearest(height))
    };
    Size {
        width: width as u32,
        height: height as u32,
    }
}
