use rustrag::{cosine, Window};
use std::{hint::black_box, time::Instant};
fn main() {
    let text = "A test sentence with 東京 and 🦀. ".repeat(32000);
    let w = Window::new(600, 80).unwrap();
    let vector: Vec<f32> = (1..=384).map(|i| i as f32).collect();
    for run in 1..=3 {
        let start = Instant::now();
        for _ in 0..40 {
            black_box(
                w.split(black_box(&text))
                    .map(|c| c.text.len())
                    .sum::<usize>(),
            );
        }
        println!(
            "{run}: chunk {:.1} MiB/s",
            40. * text.len() as f64 / 1048576. / start.elapsed().as_secs_f64()
        );
        let start = Instant::now();
        for _ in 0..200000 {
            black_box(cosine(black_box(&vector), black_box(&vector)).unwrap());
        }
        println!(
            "{run}: cosine {:.0} ns/384d",
            start.elapsed().as_nanos() as f64 / 200000.
        );
    }
}
