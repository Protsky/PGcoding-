fn main() {
    let n = 4000i64;
    let mut inside = 0;
    for y in 0..n {
        let ci = 2.0 * y as f64 / n as f64 - 1.0;
        for x in 0..n {
            let cr = 2.0 * x as f64 / n as f64 - 1.5;
            let (mut zr, mut zi) = (0.0f64, 0.0f64);
            let mut i = 0;
            let mut escaped = false;
            while i < 50 && !escaped {
                let tr = zr * zr - zi * zi + cr;
                zi = 2.0 * zr * zi + ci;
                zr = tr;
                if zr * zr + zi * zi > 4.0 {
                    escaped = true;
                }
                i += 1;
            }
            if !escaped {
                inside += 1;
            }
        }
    }
    println!("{}", inside);
}
