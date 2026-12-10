use std::hint::black_box;

fn main() {
    const M: usize = 1024;
    const N: usize = 2 * 1024;
    const K: usize = 1024;

    let a = vec![0.0f32; M * K];
    let b = vec![0.0f32; K * N];
    let mut c = vec![0.0f32; M * N];
    black_box(&a);
    black_box(&b);
    black_box(&mut c);
    gemm(M, N, K, 1.0, &a, K, &b, N, 0.0, &mut c, N, false, false);
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn gemm(
    m: usize,
    n: usize,
    k: usize,
    alpha: f32,
    a: &[f32],
    lda: usize,
    b: &[f32],
    ldb: usize,
    beta: f32,
    c: &mut [f32],
    ldc: usize,
    ta: bool,
    tb: bool,
) {
    if beta == 0.0 {
        for j in 0..n {
            c[j * ldc..j * ldc + m].fill(0.0);
        }
    } else if beta != 1.0 {
        for j in 0..n {
            for i in 0..m {
                c[j * ldc + i] *= beta;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    fn gemm_blocked<const TA: bool, const TB: bool>(
        m: usize,
        n: usize,
        k: usize,
        alpha: f32,
        a: &[f32],
        lda: usize,
        b: &[f32],
        ldb: usize,
        c: &mut [f32],
        ldc: usize,
    ) {
        const MC: usize = 64;
        const NC: usize = 64;

        const MR: usize = 4;
        const NR: usize = 4;

        #[allow(clippy::too_many_arguments)]
        #[inline(never)]
        fn micro_kernel_4x4<const TA: bool, const TB: bool>(
            k: usize,
            alpha: f32,
            a: &[f32],
            lda: usize,
            b: &[f32],
            ldb: usize,
            c: &mut [f32],
            ldc: usize,
            i: usize,
            j: usize,
            rows: usize,
            cols: usize,
        ) {
            let mut acc = [[0.0f32; MR]; NR];

            for p in 0..k {
                let mut av = [0.0f32; MR];
                let mut bv = [0.0f32; NR];
                for (r, av) in av.iter_mut().enumerate().take(rows) {
                    let ai = if TA {
                        p + (i + r) * lda
                    } else {
                        i + r + p * lda
                    };

                    *av = a[ai];
                }
                for (col, bv) in bv.iter_mut().enumerate().take(cols) {
                    let bi = if TB {
                        j + col + p * ldb
                    } else {
                        p + (j + col) * ldb
                    };

                    *bv = b[bi];
                }
                for (col, acc_col) in acc.iter_mut().enumerate().take(cols) {
                    for r in 0..rows {
                        acc_col[r] = av[r].mul_add(bv[col], acc_col[r]);
                    }
                }
            }

            for (col, acc_col) in acc.iter().enumerate().take(cols) {
                let cbase = (j + col) * ldc + i;
                for r in 0..rows {
                    c[cbase + r] = alpha.mul_add(acc_col[r], c[cbase + r]);
                }
            }
        }

        for jj in (0..n).step_by(NC) {
            let j_end = (jj + NC).min(n);
            for ii in (0..m).step_by(MC) {
                let i_end = (ii + MC).min(m);
                for j in (jj..j_end).step_by(NR) {
                    let cols = (j + NR).min(j_end) - j;
                    for i in (ii..i_end).step_by(MR) {
                        let rows = (i + MR).min(i_end) - i;
                        micro_kernel_4x4::<TA, TB>(
                            k, alpha, a, lda, b, ldb, c, ldc, i, j, rows, cols,
                        );
                    }
                }
            }
        }
    }

    match (ta, tb) {
        (false, false) => gemm_blocked::<false, false>(m, n, k, alpha, a, lda, b, ldb, c, ldc),
        (false, true) => gemm_blocked::<false, true>(m, n, k, alpha, a, lda, b, ldb, c, ldc),
        (true, false) => gemm_blocked::<true, false>(m, n, k, alpha, a, lda, b, ldb, c, ldc),
        (true, true) => gemm_blocked::<true, true>(m, n, k, alpha, a, lda, b, ldb, c, ldc),
    }
}
