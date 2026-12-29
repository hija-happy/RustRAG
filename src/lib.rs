//! Sequential local indexing and exact retrieval.
use anyhow::Result;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("expected chunk size 1..=8192 and overlap smaller than size")]
    Window,
    #[error("invalid vector: check dimensions, magnitude and finite values")]
    Vector,
    #[error("embedding provider is incompatible with this index")]
    Model,
}

#[derive(Clone, Copy, Debug)]
pub struct Window {
    size: usize,
    overlap: usize,
}
#[derive(Debug)]
pub struct Chunk<'a> {
    pub start: usize,
    pub end: usize,
    pub text: &'a str,
}

impl Window {
    pub fn new(size: usize, overlap: usize) -> Result<Self, Error> {
        if !(1..=8192).contains(&size) || overlap >= size {
            return Err(Error::Window);
        }
        Ok(Self { size, overlap })
    }
    /// Half-open Unicode scalar offsets. Borrow text and only scan a window at a time.
    pub fn split(self, text: &str) -> impl Iterator<Item = Chunk<'_>> {
        let mut rest = text;
        let mut start = 0;
        std::iter::from_fn(move || {
            if rest.is_empty() {
                return None;
            }
            let mut n = 0;
            let mut boundary = None;
            let mut bytes = 0;
            for c in rest.chars().take(self.size) {
                bytes += c.len_utf8();
                n += 1;
                if c.is_whitespace() && n >= self.overlap + (self.size - self.overlap).div_ceil(2) {
                    boundary = Some((n, bytes))
                }
            }
            let last = bytes == rest.len();
            if !last {
                if let Some(pair) = boundary {
                    (n, bytes) = pair
                }
            }
            let part = &rest[..bytes];
            let chunk = Chunk {
                start,
                end: start + n,
                text: part,
            };
            if last {
                rest = ""
            } else {
                let advance = part
                    .char_indices()
                    .rev()
                    .nth(self.overlap.saturating_sub(1))
                    .filter(|_| self.overlap > 0)
                    .map_or(bytes, |(i, _)| i);
                rest = &rest[advance..];
                start += n - self.overlap;
            }
            Some(chunk)
        })
    }
}

/// Uses double precision accumulators even for small or large f32 inputs.
pub fn cosine(a: &[f32], b: &[f32]) -> Result<f64, Error> {
    if a.len() != b.len() {
        return Err(Error::Vector);
    }
    let (mut xy, mut xx, mut yy) = (0., 0., 0.);
    for (&x, &y) in a.iter().zip(b) {
        let (x, y) = (x as f64, y as f64);
        xy += x * y;
        xx += x * x;
        yy += y * y;
    }
    let score = xy / (xx * yy).sqrt();
    if !score.is_finite() {
        return Err(Error::Vector);
    }
    Ok(score.clamp(-1., 1.))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spans() {
        let text = "猫🦀 abé\nनमस्ते";
        for n in 1..16 {
            for o in 0..n {
                let mut next = 0;
                let mut end = 0;
                for c in Window::new(n, o).unwrap().split(text) {
                    assert_eq!(c.start, next);
                    assert!(c.end > end && c.end - c.start <= n);
                    assert_eq!(
                        c.text,
                        text.chars()
                            .skip(next)
                            .take(c.end - next)
                            .collect::<String>()
                    );
                    end = c.end;
                    next = end.saturating_sub(o);
                }
                assert_eq!(end, text.chars().count());
            }
        }
        assert!(Window::new(1, 1).is_err());
        assert_eq!(
            Window::new(5, 0)
                .unwrap()
                .split("ab cdef")
                .next()
                .unwrap()
                .text,
            "ab "
        );
    }
    #[test]
    fn scores() {
        assert_eq!(cosine(&[1.], &[-2.]).unwrap(), -1.);
        for v in [&[0.][..], &[f32::NAN], &[], &[1., 2.]] {
            assert!(cosine(&[1.], v).is_err())
        }
    }
}

mod index;
mod provider;
pub use index::{Document, Hit, Report, Store};
pub use provider::{EmbeddingProvider, MiniLm};

mod answer;
pub use answer::{context, generate};
