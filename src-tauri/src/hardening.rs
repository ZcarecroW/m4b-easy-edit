//! Process hardening, first thing in `run()`. The linker flags (Control Flow Guard, CET shadow
//! stacks) are in `.cargo/config.toml`, `trim-paths` and `overflow-checks` in `Cargo.toml`.

/// Windows: libraries are loaded only from the app folder and System32 (not from the folder a file
/// was opened in: "DLL planting"), never from a network share or a file a sandboxed program wrote.
#[cfg(windows)]
pub fn harden_process() {
    use windows::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, SetDefaultDllDirectories};
    use windows::Win32::System::Threading::{ProcessImageLoadPolicy, SetProcessMitigationPolicy};

    // PROCESS_MITIGATION_IMAGE_LOAD_POLICY.Flags: NoRemoteImages | NoLowMandatoryLabelImages
    let image_load: u32 = 0b11;
    // SAFETY: a constant flag, and a local value passed with its size.
    let results = unsafe {
        [
            SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_DEFAULT_DIRS),
            SetProcessMitigationPolicy(
                ProcessImageLoadPolicy,
                std::ptr::from_ref(&image_load).cast(),
                size_of_val(&image_load),
            ),
        ]
    };
    for error in results.into_iter().filter_map(Result::err) {
        eprintln!("process hardening: {error}"); // the logger does not run yet
    }
}

/// macOS (hardened runtime, code signature) and Linux (RELRO, PIE by default) do this in the build.
#[cfg(not(windows))]
pub fn harden_process() {}
