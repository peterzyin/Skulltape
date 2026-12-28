//! Lets the compiler use the wide registers of newer processors for the loops over pixels. Every PC gets the
//! same picture: only the speed differs.

/// Runs `work` compiled for AVX2 where the processor has it. What `work` calls must be `#[inline(always)]` to
/// gain from it.
#[inline(always)]
pub fn wide<R>(work: impl FnOnce() -> R) -> R {
    #[cfg(target_arch = "x86_64")]
    {
        #[target_feature(enable = "avx2")]
        fn with_avx2<R>(work: impl FnOnce() -> R) -> R {
            work()
        }
        if std::arch::is_x86_feature_detected!("avx2") {
            // SAFETY: the processor has it.
            return unsafe { with_avx2(work) };
        }
    }
    work()
}
