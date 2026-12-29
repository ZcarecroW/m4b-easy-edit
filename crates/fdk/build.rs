//! Builds Fraunhofer's encoders from `vendor/fdk-aac` (see `vendor/README.md`).
//! Only the encoders: reading is done by their decoder in Rust.

use std::path::{Path, PathBuf};

const AAC: [&str; 7] =
    ["libAACenc", "libFDK", "libSBRenc", "libSACenc", "libMpegTPEnc", "libPCMutils", "libSYS"];

const XHE: [&str; 33] = [
    "aacfastenc",
    "applauseDetectionlib",
    "iisArithEncLib",
    "iisAudioPrerollLib",
    "iisBitFrame",
    "iisDRCGainEncLib",
    "iisDRCGainGenLib",
    "iisEncoderConfig",
    "iisEncoderConfigCTable",
    "iisLevelerLib",
    "iisLinkedList",
    "iisLoudnessLib",
    "iisLPDComLib",
    "iisLPDEncLib",
    "iisParamList",
    "iisSigMap",
    "iisSwitchingDecision",
    "iisxHEAACEncLib",
    "limiterlib",
    "mathlib",
    "mp4ASC",
    "mp4bitbuf",
    "mp4loaswrite",
    "mp4timebuf",
    "qmflib",
    "readonlybitbuf",
    "resamplelib",
    "sbrEnclib",
    "spaceEnclib",
    "statClassLib_C",
    "utillib",
    "writeonlybitbuf",
    "xHEAACEnc",
];

fn main() {
    let root = PathBuf::from("../../vendor/fdk-aac");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../vendor/fdk-aac/cpp");
    println!("cargo:rerun-if-changed=../../vendor/fdk-aac/xhe-aac");

    // AAC-LC, HE-AAC, HE-AAC v2 (C++)
    let cpp = root.join("cpp");
    let mut build = compiler();
    build.cpp(true).flag_if_supported("-fno-exceptions").flag_if_supported("-fno-rtti");
    for lib in AAC {
        build.include(cpp.join(lib).join("include"));
        build.files(sources(&cpp.join(lib).join("src"), "cpp"));
    }
    build.compile("fdk_aac_enc");

    // xHE-AAC (C)
    let xhe = root.join("xhe-aac");
    let mut build = compiler();
    for lib in XHE {
        build.include(xhe.join(lib).join("include"));
        build.files(sources(&xhe.join(lib).join("src"), "c"));
    }
    for dir in ["mp4ASC/IIS_MP4ASC_Interface", "mp4bitmux/src/aac", "resamplelib/src/polyphase"] {
        build.files(sources(&xhe.join(dir), "c"));
    }
    for dir in
        ["mp4ASC/IIS_MP4ASC_Interface", "mp4General", "mp4bitmux/src/aac", "utillib/include/IISutillib"]
    {
        build.include(xhe.join(dir));
    }
    build.compile("fdk_xhe_aac_enc");
}

/// Always optimized: a debug build of an audio encoder is too slow to test anything with it.
fn compiler() -> cc::Build {
    let mut build = cc::Build::new();
    build
        .warnings(false)
        .opt_level(3)
        // the same exploit protection as the rest of the program (.cargo/config.toml)
        .flag_if_supported("/guard:cf")
        .flag_if_supported("-fstack-protector-strong");
    build
}

fn sources(dir: &Path, extension: &str) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    let mut files: Vec<PathBuf> = entries
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|x| x == extension))
        .collect();
    files.sort();
    files
}
