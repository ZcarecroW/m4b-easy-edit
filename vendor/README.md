# Vendored source code

## fdk-aac 3.0.0

Unmodified copy of <https://github.com/mstorsjo/fdk-aac>, tag `v3.0.0`, commit `a68a51aa45d86a43c7b228e3d45624af09dcdd8d`
(everything except the `.github` folder). It holds three parts by Fraunhofer IIS:

| Folder | What | Used for | Licence |
|---|---|---|---|
| `cpp/` | AAC-LC, HE-AAC and HE-AAC v2 encoder (C++); the decoder in there is not built | writing | `NOTICE` |
| `xhe-aac/` | xHE-AAC (USAC) encoder (C) | writing | `xhe-aac/NOTICE` |
| `rust/` | AAC decoder for all of these formats in Rust | reading | `rust/NOTICE` |

Why it is copied here and not downloaded while building: the licences ask that everybody who gets the program can also get
the complete source code of these parts. This way every release of M4B Easy Edit carries it.

Do not change files in this folder. A new version: `node scripts/vendor-fdk.mjs <tag>`.
