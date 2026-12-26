//! Translators that give every program the code an earlier one gives it, but
//! for the programs their rules by hash say otherwise of
//! (`yotikz_shader::emit::rules_for`, in every entry's key): the entries the
//! earlier one kept on players' disks are theirs too, and an update to such
//! a version translates nothing again.
//!
//! A change to any of a translator's sources names it anew
//! (`super::Made::identity`), so a pair here holds for the very sources it
//! was made for and lapses with the next change to them. This file is none
//! of them. To add a pair, with the earlier version's `crates` folder in
//! `YOTIKZ_EARLIER`:
//!
//! 1. `cargo test --release -p yotikz-gpu kept::tests::same_code -- --ignored --nocapture`
//!    with `YOTIKZ_CACHE_DIR` the cache of a game played with that version:
//!    every program of the title is translated and compared with the entry
//!    that version kept, byte for byte. Only then
//! 2. `cargo test --release -p yotikz-gpu kept::tests::table -- --ignored --nocapture`
//!    writes [`SAME`]'s file, `kept/same.rs`.

/// This translator, then the earlier one, by what each was made with
/// (`super::Made::identity`): a pair for each way the launcher starts the
/// title on each kind of card.
const SAME: &[([u8; 32], [u8; 32])] = include!("kept/same.rs");

/// The identity whose entries the translator `made` uses: an earlier one's
/// whose code it gives, or its own.
pub(super) fn earlier(made: [u8; 32]) -> [u8; 32] {
    match SAME.iter().find(|(this, _)| *this == made) {
        Some(&(_, earlier)) => {
            tracing::info!("shader cache: this translator gives the code of an earlier version's, whose entries are used");
            earlier
        }
        None => made,
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

    use yotikz_pipeline::CacheKey;

    use super::super::*;

    /// The files of an earlier version a translator is named by, from its
    /// `crates` folder: its sources in their order, and its switches.
    struct Earlier {
        sources: Vec<String>,
        switches: Vec<String>,
        amd: String,
    }

    fn quoted(text: &str, from: &str) -> Vec<String> {
        let body = &text[text.find(from).expect("not in the earlier version's lib.rs")..];
        let body = &body[..body.find("\n]").or_else(|| body.find("\n    ]")).expect("no end")];
        body.lines().skip(1).filter_map(|l| Some(l.split('"').nth(1)?.to_owned())).collect()
    }

    impl Earlier {
        fn read(crates: &Path) -> Self {
            let file = |p: PathBuf| std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())).replace("\r\n", "\n");
            let src = crates.join("yotikz-shader/src");
            let lib = file(src.join("lib.rs"));
            let list = &lib[lib.find("pub fn sources()").expect("sources()")..];
            let list = &list[..list.find("\n    ]").expect("the list's end")];
            let names = list.lines().filter_map(|l| l.split("include_str!(\"").nth(1)?.split('"').next());
            let mut sources: Vec<String> = names.map(|n| file(src.join(n))).collect();
            sources.push(file(crates.join("yotikz-gpu/src/shader_cache.rs")));
            Self { sources, switches: quoted(&lib, "pub const SWITCHES"), amd: file(src.join("emit/amd.rs")) }
        }
    }

    /// A way a player's game is started: the card (0: not AMD's, else its
    /// generation), waves of 32, the fast math.
    #[derive(Clone, Copy)]
    struct Way {
        amd: u8,
        wave32: bool,
        fast_math: u32,
    }

    fn ways() -> Vec<Way> {
        let mut ways = Vec::new();
        for amd in 0..=5 {
            for wave32 in [true, false] {
                for fast_math in 0..=2 {
                    ways.push(Way { amd, wave32, fast_math });
                }
            }
        }
        ways
    }

    fn identity<'a>(sources: Vec<&'a str>, switches: impl Iterator<Item = &'a str>, amd: &'a str, way: Way) -> [u8; 32] {
        // (The launcher sets the switch only where it asks for something.)
        let value = |name: &str| (name == "YOTIKZ_FAST_MATH" && way.fast_math > 0).then(|| OsString::from(way.fast_math.to_string()));
        Made {
            sources,
            limit: yotikz_shader::emit::DEFAULT_LOOP_LIMIT,
            views: [999_999, crate::descriptor::host::title_end(1_000_000)],
            wave32: way.wave32,
            amd: (way.amd != 0).then_some((way.amd, amd)),
            switches: switches.map(|name| (name, value(name))).collect(),
            opt: yotikz_shader::emit::shader_opt(),
        }
        .identity()
    }

    fn pair(earlier: &Earlier, way: Way) -> ([u8; 32], [u8; 32]) {
        let ours = yotikz_shader::sources().iter().copied().chain([include_str!("../shader_cache.rs")]).collect();
        let theirs = earlier.sources.iter().map(String::as_str).collect();
        (
            identity(ours, yotikz_shader::SWITCHES.iter().copied(), yotikz_shader::emit::amd::source(), way),
            identity(theirs, earlier.switches.iter().map(String::as_str), &earlier.amd, way),
        )
    }

    fn earlier_version() -> Earlier {
        Earlier::read(Path::new(&std::env::var_os("YOTIKZ_EARLIER").expect("YOTIKZ_EARLIER: the earlier version's crates folder")))
    }

    #[test]
    #[ignore = "writes the table"]
    fn table() {
        let earlier = earlier_version();
        assert!(earlier.amd == yotikz_shader::emit::amd::source(), "what the translation does for AMD changed: no AMD pair holds");
        let hex = |id: [u8; 32]| id.iter().map(|b| format!("0x{b:02x}")).collect::<Vec<_>>().join(", ");
        let mut text = "// Written by `kept::tests::table` (see `kept.rs`): do not edit.\n&[\n".to_owned();
        for way in ways() {
            let (this, that) = pair(&earlier, way);
            text += &format!("    // amd {}, waves of 32 {}, fast math {}\n    ([{}],\n     [{}]),\n", way.amd, way.wave32, way.fast_math, hex(this), hex(that));
        }
        text += "]\n";
        let to = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/shader_cache/kept/same.rs");
        std::fs::write(&to, text).expect("the table's file");
        println!("{} pairs written to {}", ways().len(), to.display());
    }

    /// What the shader and pipeline tables of a played game weigh in the PC's memory, with
    /// `YOTIKZ_CACHE_DIR` its cache (read only) and `YOTIKZ_EARLIER` as for [`same_code`].
    #[test]
    #[ignore = "needs a played game's cache"]
    fn weigh() {
        let private = || crate::host::private_resident() as f64 / 1e6;
        let that = pair(&earlier_version(), Way { amd: 0, wave32: true, fast_math: 2 }).1;
        let dir = PathBuf::from(std::env::var_os("YOTIKZ_CACHE_DIR").expect("YOTIKZ_CACHE_DIR"));
        let cache = Cache::open(dir.join("shaders")).expect("the cache");
        let mut at = private();
        let mut step = |what: &str| {
            let now = private();
            println!("{what}: {:+.0} MB", now - at);
            at = now;
        };
        let list = crate::pipeline::created::parse(&std::fs::read(dir.join("pipelines/created-pipelines.bin")).unwrap()).0;
        step(&format!("{} creations read", list.len()));
        let states: Vec<_> = list.iter().filter_map(|l| l.graphics()).collect();
        step(&format!("{} graphics states of {} bytes", states.len(), size_of_val(&*states[0])));
        let stored = crate::pipeline::created::parse_shaders(&std::fs::read(dir.join("pipelines/created-shaders.bin")).unwrap()).0;
        step(&format!("{} containers", stored.len()));
        let all: Vec<_> = stored.values().collect();
        let next = AtomicUsize::new(0);
        let kept = std::sync::Mutex::new(Vec::new());
        std::thread::scope(|s| {
            for _ in 0..6 {
                s.spawn(|| {
                    while let Some(container) = all.get(next.fetch_add(1, Relaxed)) {
                        let rules = yotikz_shader::emit::rules_for(container);
                        let input = [&that[..], &[1], &[0], &rules[..], &container[..]].concat();
                        let converter = Translate { id: "shader.dxil", translate: |_: &[u8]| Err(String::new()), ran: AtomicBool::new(false) };
                        if let Some(shader) = std::fs::read(cache.path_for(&CacheKey::new(&converter, &input))).ok().and_then(|b| decode(&b)) {
                            kept.lock().unwrap().push(shader);
                        }
                    }
                });
            }
        });
        let mut kept = kept.into_inner().unwrap();
        let code: usize = kept.iter().map(|s| s.dxil.len()).sum();
        step(&format!("{} translations, {:.0} MB of code", kept.len(), code as f64 / 1e6));
        for s in &mut kept {
            s.dxil = Vec::new();
        }
        step("their code let go");
        drop(kept);
        step("the rest of them let go");
    }

    /// Run with `YOTIKZ_FAST_MATH` as the game was played with.
    #[test]
    #[ignore = "needs a played game's cache"]
    fn same_code() {
        yotikz_shader::emit::set_host_max_wave(32);
        yotikz_shader::emit::set_view_heap_limit(999_999);
        yotikz_shader::emit::set_view_title_limit(crate::descriptor::host::title_end(1_000_000));
        let fast_math = std::env::var("YOTIKZ_FAST_MATH").ok().and_then(|v| v.parse().ok()).expect("YOTIKZ_FAST_MATH");
        let (_, that) = pair(&earlier_version(), Way { amd: 0, wave32: true, fast_math });
        let dir = PathBuf::from(std::env::var_os("YOTIKZ_CACHE_DIR").expect("YOTIKZ_CACHE_DIR"));
        let cache = Cache::open(dir.join("shaders")).expect("the cache");
        let stored = crate::pipeline::created::parse_shaders(&std::fs::read(dir.join("pipelines/created-shaders.bin")).expect("the shaders")).0;
        let all: Vec<_> = stored.into_iter().collect();
        let [same, other, none, failed, ruled, masked] = [const { AtomicU64::new(0) }; 6];
        let next = AtomicUsize::new(0);
        let listed = std::sync::Mutex::new(Vec::new());
        std::thread::scope(|s| {
            for _ in 0..std::thread::available_parallelism().map_or(4, usize::from) {
                s.spawn(|| {
                    while let Some((hash, container)) = all.get(next.fetch_add(1, Relaxed)) {
                        let rules = yotikz_shader::emit::rules_for(container);
                        let windowed = u64::from_str_radix(hash, 16).is_ok_and(yotikz_shader::emit::windowed);
                        if windowed {
                            ruled.fetch_add(1, Relaxed);
                            continue;
                        }
                        let input = [&that[..], &[1], &[0], &rules[..], container].concat();
                        type Translator = fn(&[u8]) -> Result<HostShader, yotikz_shader::ShaderError>;
                        let forms: [(&'static str, Translator); 3] = [
                            ("shader.dxil", yotikz_shader::emit::translate),
                            ("shader-quad-mask.dxil", yotikz_shader::emit::translate_quad_masked),
                            ("shader-paired.dxil", yotikz_shader::emit::translate_paired),
                        ];
                        for (id, form) in forms {
                            let variant = id != "shader.dxil";
                            let converter = Translate { id, translate: |_: &[u8]| Err(String::new()), ran: AtomicBool::new(false) };
                            let Ok(kept) = std::fs::read(cache.path_for(&CacheKey::new(&converter, &input))) else {
                                if !variant {
                                    none.fetch_add(1, Relaxed);
                                }
                                continue;
                            };
                            match form(container) {
                                Ok(shader) if encode(&shader) == kept => {
                                    same.fetch_add(1, Relaxed);
                                    masked.fetch_add(u64::from(variant), Relaxed);
                                }
                                Ok(_) => {
                                    other.fetch_add(1, Relaxed);
                                    listed.lock().unwrap().push(format!("{hash} {id}"));
                                }
                                Err(_) => {
                                    failed.fetch_add(1, Relaxed);
                                    listed.lock().unwrap().push(format!("{hash} {id}: does not translate"));
                                }
                            }
                        }
                    }
                });
            }
        });
        let [same, other, none, failed, ruled, masked] = [same, other, none, failed, ruled, masked].map(|n| n.into_inner());
        println!(
            "{} programs: {same} entries the same byte for byte ({masked} of them variants), {other} not the same, \
             {failed} that do not translate now, {none} programs with no entry kept, {ruled} left out (read their constants another way)",
            all.len()
        );
        for l in listed.into_inner().unwrap().iter().take(40) {
            println!("  {l}");
        }
        assert!(other == 0 && failed == 0 && same > 0);
    }
}
