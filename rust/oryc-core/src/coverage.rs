//! Support for coverage builds. It does nothing in any other build.

/// Writes the coverage data of an instrumented build, for a process that Windows
/// ends before it can, through `ExitProcess` or by closing its job.
pub fn save() {
    #[cfg(coverage)]
    {
        unsafe extern "C" {
            fn __llvm_profile_write_file() -> std::ffi::c_int;
        }
        // SAFETY: the profile runtime linked into instrumented builds provides it.
        unsafe { __llvm_profile_write_file() };
    }
}
