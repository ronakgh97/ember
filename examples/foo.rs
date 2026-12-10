use std::hint::black_box;

const N: usize = 8 << 20;
const ITERATIONS: usize = 123_456_789;

fn main() {
    let mut next = vec![0usize; N];
    let mut values = vec![0u64; N];

    let mut indices: Vec<usize> = (0..N).collect();
    let mut rng = 0x123456789ABCDEFu64;
    for i in (1..N).rev() {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;

        let j = (rng as usize) % (i + 1);
        indices.swap(i, j);
    }
    for i in 0..N {
        next[indices[i]] = indices[(i + 1) % N];

        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;

        values[i] = rng;
    }

    let result = process(&next, &values);
    println!("{result}");
}

#[inline(never)]
fn process(next: &[usize], values: &[u64]) -> u64 {
    let mut cursor = 0usize;
    let mut accumulator = 0u64;

    for i in 0..ITERATIONS {
        // random memory access
        cursor = next[cursor];

        let value = black_box(values[cursor]);

        // data-dependent, difficult-to-predict branches
        if value & 1 == 0 {
            accumulator = accumulator.wrapping_add(value);
        } else if value & 3 == 1 {
            accumulator ^= value.rotate_left(17);
        } else if value & 7 == 3 {
            accumulator = accumulator.wrapping_mul(value | 9);
        } else {
            accumulator = accumulator.wrapping_sub(value);
        }

        if accumulator & 0xFF == 0x44 {
            accumulator ^= cursor as u64;
        }
        if i & 0xFFFF == 0 {
            accumulator = accumulator.rotate_left(13);
        }
    }

    black_box(accumulator)
}
