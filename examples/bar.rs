use std::hint::black_box;

const N: usize = 64 << 20;
const ITERATIONS: usize = 678_901_234;

#[inline(always)]
fn process(values: &[u64], iterations: usize) -> u64 {
    let mut accumulator = 0u64;

    for i in 0..iterations {
        let index = i & (N - 1);
        let value = unsafe { *values.get_unchecked(index) };

        // predictable arithmetic, no data-dependent branches
        accumulator = accumulator.wrapping_add(value).rotate_left(7) ^ (value >> 3);
    }

    black_box(accumulator)
}

fn main() {
    let values: Vec<u64> = (0..N)
        .map(|i| (i as u64).wrapping_mul(0x9E3779B97F4A7C15))
        .collect();

    black_box(&values);
    let result = process(&values, ITERATIONS);

    println!("{result}");
}
