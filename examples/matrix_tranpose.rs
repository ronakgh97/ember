use rayon::prelude::*;
use std::arch::x86_64::{
    _mm256_loadu_ps, _mm256_permute2f128_ps, _mm256_shuffle_ps, _mm256_storeu_ps,
    _mm256_unpackhi_ps, _mm256_unpacklo_ps,
};
use std::hint::black_box;

fn main() {
    const M: usize = 16384;
    const K: usize = 14 * 1024;
    const N: usize = 16384;

    unsafe {
        std::env::set_var("RAYON_NUM_THREADS", "6");
    }

    let a: Vec<f32> = (0..M * K).map(|_| fastrand::f32()).collect();
    let mut b = vec![0.0f32; K * N];

    black_box(&a);
    black_box(&mut b);
    transpose(&a, &mut b, M, K);
}

#[inline(never)]
fn transpose(src: &[f32], dst: &mut [f32], rows: usize, cols: usize) {
    const BLOCK: usize = 256;
    dst.par_chunks_mut(BLOCK * rows)
        .enumerate()
        .for_each(|(b, d)| {
            let c0 = b * BLOCK;
            let c1 = (c0 + BLOCK).min(cols);
            transpose_range(src, d, rows, cols, c0, c1);
        });
}

#[inline(never)]
fn transpose_range(src: &[f32], dst: &mut [f32], rows: usize, cols: usize, c0: usize, c1: usize) {
    const LANE: usize = 8;
    const TILE: usize = 256;

    for ii in (0..rows).step_by(TILE) {
        for jj in (c0..c1).step_by(TILE) {
            let i_max = (ii + TILE).min(rows);
            let j_max = (jj + TILE).min(c1);

            unsafe {
                for i in (ii..i_max).step_by(LANE) {
                    for j in (jj..j_max).step_by(LANE) {
                        let i_end = (i + LANE).min(i_max);
                        let j_end = (j + LANE).min(j_max);

                        if i_end - i == LANE && j_end - j == LANE {
                            let src_ptr = src.as_ptr().add(i * cols + j);
                            let dst_ptr = dst.as_mut_ptr().add((j - c0) * rows + i);
                            transpose_8x8_avx2(src_ptr, cols, dst_ptr, rows);
                        } else {
                            for x in i..i_end {
                                for y in j..j_end {
                                    *dst.get_unchecked_mut((y - c0) * rows + x) =
                                        *src.get_unchecked(x * cols + y);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[inline(never)]
unsafe fn transpose_8x8_avx2(src: *const f32, src_stride: usize, dst: *mut f32, dst_stride: usize) {
    unsafe {
        // load 8 source rows
        let r0 = _mm256_loadu_ps(src);
        let r1 = _mm256_loadu_ps(src.add(src_stride));
        let r2 = _mm256_loadu_ps(src.add(src_stride * 2));
        let r3 = _mm256_loadu_ps(src.add(src_stride * 3));
        let r4 = _mm256_loadu_ps(src.add(src_stride * 4));
        let r5 = _mm256_loadu_ps(src.add(src_stride * 5));
        let r6 = _mm256_loadu_ps(src.add(src_stride * 6));
        let r7 = _mm256_loadu_ps(src.add(src_stride * 7));

        let t0 = _mm256_unpacklo_ps(r0, r1);
        let t1 = _mm256_unpackhi_ps(r0, r1);
        let t2 = _mm256_unpacklo_ps(r2, r3);
        let t3 = _mm256_unpackhi_ps(r2, r3);
        let t4 = _mm256_unpacklo_ps(r4, r5);
        let t5 = _mm256_unpackhi_ps(r4, r5);
        let t6 = _mm256_unpacklo_ps(r6, r7);
        let t7 = _mm256_unpackhi_ps(r6, r7);

        let u0 = _mm256_shuffle_ps(t0, t2, 0x44);
        let u1 = _mm256_shuffle_ps(t0, t2, 0xEE);
        let u2 = _mm256_shuffle_ps(t1, t3, 0x44);
        let u3 = _mm256_shuffle_ps(t1, t3, 0xEE);
        let u4 = _mm256_shuffle_ps(t4, t6, 0x44);
        let u5 = _mm256_shuffle_ps(t4, t6, 0xEE);
        let u6 = _mm256_shuffle_ps(t5, t7, 0x44);
        let u7 = _mm256_shuffle_ps(t5, t7, 0xEE);

        let v0 = _mm256_permute2f128_ps(u0, u4, 0x20);
        let v1 = _mm256_permute2f128_ps(u1, u5, 0x20);
        let v2 = _mm256_permute2f128_ps(u2, u6, 0x20);
        let v3 = _mm256_permute2f128_ps(u3, u7, 0x20);
        let v4 = _mm256_permute2f128_ps(u0, u4, 0x31);
        let v5 = _mm256_permute2f128_ps(u1, u5, 0x31);
        let v6 = _mm256_permute2f128_ps(u2, u6, 0x31);
        let v7 = _mm256_permute2f128_ps(u3, u7, 0x31);

        _mm256_storeu_ps(dst, v0);
        _mm256_storeu_ps(dst.add(dst_stride), v1);
        _mm256_storeu_ps(dst.add(dst_stride * 2), v2);
        _mm256_storeu_ps(dst.add(dst_stride * 3), v3);
        _mm256_storeu_ps(dst.add(dst_stride * 4), v4);
        _mm256_storeu_ps(dst.add(dst_stride * 5), v5);
        _mm256_storeu_ps(dst.add(dst_stride * 6), v6);
        _mm256_storeu_ps(dst.add(dst_stride * 7), v7);
    }
}
