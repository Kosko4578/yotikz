//! Two codes of a program measured side by side, a development tool that is off unless its
//! folder is there: `shader-ab` beside the executable, holding `<hash>.<stage>.dxil` (the 16
//! hex digits the layer prints for a program, and `vertex`, `pixel`, `compute` or `mesh`).
//!
//! A title pipeline with such a program runs, every other frame, a host pipeline of its own
//! made with the file's code in place of the translation's (`crate::pipeline::host_pipeline`):
//! the two run over the same scenes a frame apart, which runs of their own, minutes apart,
//! never do (the same draws differed by half between two runs standing at one spot). With
//! `YOTIKZ_CARD_TIMES` the second's work goes under the program's hash and `~b`, and the
//! report lists more kinds, so that both of a pipeline are in it.
//!
//! A file is the translator's output for the program (an experimental build's `translate
//! --out`): only the code is swapped, the translation's interface and everything the layer
//! takes from it stay as they are. Before the variant is made the frame runs the
//! translation's (nothing waits for it).

use std::collections::HashMap;
use std::sync::OnceLock;

/// The folder's files, by (hash, stage), their digests set; read once.
fn files() -> &'static HashMap<(String, String), Vec<u8>> {
    static FILES: OnceLock<HashMap<(String, String), Vec<u8>>> = OnceLock::new();
    FILES.get_or_init(|| {
        let mut files = HashMap::new();
        let Some(dir) = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("shader-ab"))) else {
            return files;
        };
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return files;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let mut parts = name.split('.');
            let (Some(hash), Some(stage), Some("dxil"), None) = (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let known = matches!(stage, "vertex" | "pixel" | "compute" | "mesh");
            if hash.len() != 16 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) || !known {
                continue;
            }
            let Ok(mut bytes) = std::fs::read(entry.path()) else { continue };
            if bytes.len() < 20 || &bytes[..4] != b"DXBC" {
                tracing::warn!(file = %name, "shader A/B: not a container, left out");
                continue;
            }
            let digest = yotikz_shader::emit::container_digest(&bytes);
            bytes[4..20].copy_from_slice(&digest);
            files.insert((hash.to_ascii_lowercase(), stage.to_owned()), bytes);
        }
        if !files.is_empty() {
            tracing::info!(
                folder = %dir.display(),
                programs = files.len(),
                "shader A/B: these programs run the folder's code every other frame (`~b` in the card's times)"
            );
        }
        files
    })
}

/// Whether the folder holds a program's code.
pub(crate) fn on() -> bool {
    !files().is_empty()
}

/// The folder's code for program `hash` of `stage`.
pub(crate) fn code(hash: &str, stage: &str) -> Option<&'static [u8]> {
    files().get(&(hash.to_owned(), stage.to_owned())).map(Vec::as_slice)
}

/// Whether this frame runs the folder's code: two frames in four (the title does some of its work
/// every other frame, and one in two would set that against the code), or the turns of
/// `shaderab` (`YOTIKZ_TURNS`).
pub(crate) fn second() -> bool {
    use crate::turns::{Way, on, takes};
    if takes(Way::ShaderAb) { on(Way::ShaderAb) } else { crate::frame::current() / 2 % 2 == 1 }
}
