//! Translated shaders kept on disk (decision 0003): under the configured
//! cache folder, keyed by the container's content, by the translator
//! that translated it (the BLAKE3 of its sources and settings, [`build`]),
//! and by the rules by hash that apply to the container's program
//! (`yotikz_shader::emit::rules_for`), so a changed translator never serves
//! an old translation, one that did not change keeps its translations
//! through a rebuild, and a rule by hash edited, added or removed translates
//! again only the programs it applies to. Entries go through
//! `yotikz-pipeline`'s content-addressed cache, which writes them
//! atomically; an entry that does not read back is translated again.
//!
//! The entry is our own encoding of [`HostShader`]: a field added to it
//! must be added to `encode` and `decode` too (entries of older builds
//! are ignored anyway).

use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use yotikz_pipeline::{Cache, Converter};
use yotikz_shader::emit::{HostShader, StaticSampler, UserData};
use yotikz_shader::resource::RootIndexedView;
use yotikz_shader::{HwStage, RootType};

use crate::pipeline::Form;

static CACHE: OnceLock<Cache> = OnceLock::new();
static HITS: AtomicU64 = AtomicU64::new(0);
static MISSES: AtomicU64 = AtomicU64::new(0);

/// Keeps translated shaders in `dir` from now on.
pub fn use_shader_cache(dir: PathBuf) {
    match Cache::open(dir) {
        Ok(cache) => {
            let _ = CACHE.set(cache);
        }
        Err(e) => tracing::warn!(error = %e, "shader cache: cannot be opened, every shader is translated afresh"),
    }
}

/// Shaders found in the cache and translated since the start.
pub(crate) fn counts() -> (u64, u64) {
    (HITS.load(Ordering::Relaxed), MISSES.load(Ordering::Relaxed))
}

/// What identifies this translator: the BLAKE3 of its sources
/// (`yotikz_shader::sources`: the rules by hash are not among them, each
/// program's key takes its own, [`cached`]), of this file (the entries' encoding), of
/// the package version, and of the translation settings it runs with (the loop limit, the view heap's null slot and the
/// end of the title's slots there, the clean-up passes, and every
/// `YOTIKZ_` switch a translation reads, `yotikz_shader::SWITCHES`).
pub(crate) fn build() -> &'static [u8; 32] {
    static BUILD: OnceLock<[u8; 32]> = OnceLock::new();
    BUILD.get_or_init(|| {
        let limit = yotikz_shader::emit::loop_limit();
        if limit != yotikz_shader::emit::DEFAULT_LOOP_LIMIT {
            tracing::info!(
                limit,
                "YOTIKZ_SHADER_LOOP_LIMIT: translated loops stop sooner"
            );
        }
        let mut hash = blake3::Hasher::new();
        for source in yotikz_shader::sources().iter().copied().chain([include_str!("shader_cache.rs")]) {
            hash.update(&(source.len() as u64).to_le_bytes());
            hash.update(source.as_bytes());
        }
        hash.update(env!("CARGO_PKG_VERSION").as_bytes());
        hash.update(&limit.to_le_bytes());
        // So are the view heap's null slot (it differs by host GPU) and the
        // null slot that ends the title's slots there (it follows from the
        // host's own regions, `descriptor/host.rs`): a translation cached
        // with another clamp must not be served.
        crate::descriptor::host::probe_view_limit();
        hash.update(&yotikz_shader::emit::view_heap_limit().to_le_bytes());
        hash.update(&yotikz_shader::emit::view_title_limit().to_le_bytes());
        // And whether the host runs waves of 32 (wave64 programs are made
        // for them then): known once the host is made, as it is now.
        hash.update(&[u8::from(yotikz_shader::emit::host_uses_wave32())]);
        // And, on an AMD card only, its generation and what the translation does for AMD
        // (`yotikz_shader::emit::amd`, kept out of `sources`): a change there translates again
        // on AMD cards and nowhere else.
        let amd = yotikz_shader::emit::amd::host();
        if amd != yotikz_shader::emit::amd::Generation::NotAmd {
            hash.update(&[amd as u8]);
            hash.update(yotikz_shader::emit::amd::source().as_bytes());
        }
        // So are the switches a translation reads: without them here a
        // run with a translator switch set is served the translations an
        // earlier run of the same executable cached with the switch unset.
        // (`YOTIKZ_HALF_PAIRS` by the level it gives on this host: its default follows the host's card
        // and whether it runs under Wine, known once the host is made)
        hash.update(&switches(|name| std::env::var_os(name), yotikz_shader::emit::hpairs::default_on()));
        // And which clean-up passes ran over the translated code.
        hash.update(&yotikz_shader::emit::shader_opt().to_le_bytes());
        *hash.finalize().as_bytes()
    })
}

/// The translator's switches (`yotikz_shader::SWITCHES`) as [`build`] takes them, each read by
/// `var`, on a host where the 16-bit pairs are on by default or not (`half_pairs_on`): `NAME=` and
/// what the key takes of its value (`yotikz_shader::switch_key`), then a 0.
fn switches(var: impl Fn(&str) -> Option<std::ffi::OsString>, half_pairs_on: bool) -> Vec<u8> {
    let mut out = Vec::new();
    for name in yotikz_shader::SWITCHES {
        out.extend(name.as_bytes());
        out.push(b'=');
        if let Some(value) = yotikz_shader::switch_key(name, var(name).as_deref(), half_pairs_on) {
            out.extend(value);
        }
        out.push(0);
    }
    out
}

type Translator = fn(&[u8]) -> Result<HostShader, yotikz_shader::ShaderError>;

/// A form's cache entry name (its converter's) and its translation.
fn converter(form: Form) -> (&'static str, Translator) {
    use yotikz_shader::emit;
    match form {
        Form::Plain => ("shader.dxil", emit::translate),
        Form::QuadMasked => ("shader-quad-mask.dxil", emit::translate_quad_masked),
        Form::Unpacked => ("shader-unpacked.dxil", emit::translate_unpacked),
        Form::QuadMaskedUnpacked => ("shader-quad-mask-unpacked.dxil", emit::translate_quad_masked_unpacked),
    }
}

pub(crate) fn host_shader_as(form: Form, container: &[u8]) -> Result<HostShader, String> {
    let (id, translate) = converter(form);
    translation(container, id, |c| translate(c).map_err(|e| e.to_string()))
}

fn translation(
    container: &[u8],
    id: &'static str,
    translate: impl Fn(&[u8]) -> Result<HostShader, String> + Send + Sync,
) -> Result<HostShader, String> {
    match CACHE.get() {
        Some(cache) => cached(
            cache,
            id,
            build(),
            yotikz_shader::emit::host_uses_wave32(),
            yotikz_shader::emit::differs_by_diagnostics(container),
            &yotikz_shader::emit::rules_for(container),
            container,
            translate,
        ),
        None => translate(container),
    }
}

/// The cache entry's converter: the build, host wave mode, diagnostics mark,
/// rules and container in ([`KEYED`] bytes before the container), the encoded
/// translation out. `ran` tells a miss from a hit.
struct Translate<F> {
    /// The converter's name: the translation or its quad mask variant.
    id: &'static str,
    translate: F,
    ran: AtomicBool,
}

impl<F: Fn(&[u8]) -> Result<HostShader, String> + Send + Sync> Converter for Translate<F> {
    fn id(&self) -> &'static str {
        self.id
    }
    fn version(&self) -> u32 {
        // Version 1 did not distinguish translations made for 32-lane hosts.
        2
    }
    fn convert(&self, input: &[u8]) -> anyhow::Result<Vec<u8>> {
        self.ran.store(true, Ordering::Relaxed);
        let shader = (self.translate)(&input[KEYED..]).map_err(anyhow::Error::msg)?;
        let _zone = yotikz_tracy::zone!("shader cache: encode");
        Ok(encode(&shader))
    }
}

/// The key's bytes before the container: the build, the host wave mode, the
/// diagnostics mark and the rules.
const KEYED: usize = 32 + 1 + 1 + 32;

/// `diagnostics`: whether this build's translation of the container is one a
/// build without the diagnostics feature does not make
/// (`yotikz_shader::emit::differs_by_diagnostics`). Only those entries are
/// kept apart: every other translation is the same in both builds, which
/// share them. `rules`: the digest of the rules by hash that apply to the
/// container's program (`yotikz_shader::emit::rules_for`).
fn cached(
    cache: &Cache,
    id: &'static str,
    build: &[u8; 32],
    wave32: bool,
    diagnostics: bool,
    rules: &[u8; 32],
    container: &[u8],
    translate: impl Fn(&[u8]) -> Result<HostShader, String> + Send + Sync,
) -> Result<HostShader, String> {
    let input = [&build[..], &[u8::from(wave32)], &[u8::from(diagnostics)], &rules[..], container].concat();
    debug_assert_eq!(input.len(), KEYED + container.len());
    let converter = Translate {
        id,
        translate,
        ran: AtomicBool::new(false),
    };
    for _ in 0..2 {
        let path = cache
            .get_or_convert(&converter, &input)
            .map_err(|e| format!("{e:#}"))?;
        let read = {
            let _zone = yotikz_tracy::zone!("shader cache: read");
            std::fs::read(&path).ok().and_then(|b| decode(&b))
        };
        if let Some(shader) = read {
            let (counter, what) = if converter.ran.load(Ordering::Relaxed) {
                (&MISSES, "translated and cached")
            } else {
                (&HITS, "from the cache")
            };
            counter.fetch_add(1, Ordering::Relaxed);
            tracing::trace!(path = %path.display(), "shader cache: {what}");
            return Ok(shader);
        }
        tracing::debug!(path = %path.display(), "shader cache: entry unreadable, translated again");
        let _ = std::fs::remove_file(&path);
    }
    MISSES.fetch_add(1, Ordering::Relaxed);
    (converter.translate)(container)
}

const MAGIC: &[u8; 4] = b"VSH1";
const STAGES: [HwStage; 8] = [
    HwStage::Ls,
    HwStage::Hs,
    HwStage::Es,
    HwStage::Gs,
    HwStage::Vs,
    HwStage::Ps,
    HwStage::Ms,
    HwStage::Cs,
];

fn root_code(r: RootType) -> u32 {
    match r {
        RootType::Constants => 0,
        RootType::Descriptor => 1,
        RootType::Table => 2,
        RootType::ImmediateSampler => 3,
        RootType::ResourceHeap => 4,
        RootType::SamplerHeap => 5,
        RootType::Other(x) => 6 + x,
    }
}

fn root_type(code: u32) -> RootType {
    match code {
        0 => RootType::Constants,
        1 => RootType::Descriptor,
        2 => RootType::Table,
        3 => RootType::ImmediateSampler,
        4 => RootType::ResourceHeap,
        5 => RootType::SamplerHeap,
        x => RootType::Other(x - 6),
    }
}

/// Little-endian words and length-prefixed lists.
fn encode(s: &HostShader) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    let word = |out: &mut Vec<u8>, v: u32| out.extend(v.to_le_bytes());
    let stage = STAGES.iter().position(|&x| x == s.stage).unwrap_or(0) as u32;
    word(&mut out, stage);
    word(&mut out, s.dxil.len() as u32);
    out.extend(&s.dxil);
    word(&mut out, s.user_data.len() as u32);
    for u in &s.user_data {
        for v in [u.index, u32::from(u.slot), root_code(u.root), u.dword] {
            word(&mut out, v);
        }
    }
    word(&mut out, s.samplers.len() as u32);
    for sampler in &s.samplers {
        for &v in sampler {
            word(&mut out, v);
        }
    }
    word(&mut out, s.static_samplers.len() as u32);
    for t in &s.static_samplers {
        let [u, v, w] = t.address;
        let words = [
            t.filter,
            u,
            v,
            w,
            t.mip_lod_bias.to_bits(),
            t.max_anisotropy,
            t.comparison,
            t.border,
            t.min_lod.to_bits(),
            t.max_lod.to_bits(),
        ];
        for v in words {
            word(&mut out, v);
        }
    }
    for slots in [&s.root_cbvs, &s.root_srvs, &s.root_uavs] {
        word(&mut out, slots.len() as u32);
        out.extend(slots);
    }
    word(&mut out, s.root_indexed_views.len() as u32);
    for view in &s.root_indexed_views {
        for value in [
            u32::from(view.table_slot),
            u32::from(view.constant_slot),
            view.constant_dword,
            view.byte_offset,
            u32::from(view.shift),
        ] {
            word(&mut out, value);
        }
    }
    word(&mut out, s.half_views.len() as u32);
    for &(slot, dword) in &s.half_views {
        word(&mut out, u32::from(slot));
        word(&mut out, dword);
    }
    word(&mut out, s.half_accesses);
    for n in s.lds_meetings {
        word(&mut out, n);
    }
    word(&mut out, s.constant_reads.len() as u32);
    for &(slot, dword, end, computed) in &s.constant_reads {
        for value in [u32::from(slot), dword, end, computed] {
            word(&mut out, value);
        }
    }
    word(&mut out, s.slot_views.len() as u32);
    for &(slot, entry) in &s.slot_views {
        word(&mut out, u32::from(slot));
        word(&mut out, entry);
    }
    word(&mut out, u32::from(s.packed_outputs));
    out
}

fn decode(bytes: &[u8]) -> Option<HostShader> {
    struct Reader<'a>(&'a [u8]);
    impl<'a> Reader<'a> {
        fn take(&mut self, n: usize) -> Option<&'a [u8]> {
            let (head, rest) = self.0.split_at_checked(n)?;
            self.0 = rest;
            Some(head)
        }
        fn word(&mut self) -> Option<u32> {
            Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
        }
        fn list(&mut self) -> Option<Vec<u8>> {
            let n = self.word()? as usize;
            Some(self.take(n)?.to_vec())
        }
    }
    let mut r = Reader(bytes);
    if r.take(4)? != MAGIC {
        return None;
    }
    let stage = *STAGES.get(r.word()? as usize)?;
    let dxil = r.list()?;
    let n = r.word()? as usize;
    let mut user_data = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        user_data.push(UserData {
            index: r.word()?,
            slot: u8::try_from(r.word()?).ok()?,
            root: root_type(r.word()?),
            dword: r.word()?,
        });
    }
    let n = r.word()? as usize;
    let mut samplers = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        samplers.push([r.word()?, r.word()?, r.word()?, r.word()?]);
    }
    let n = r.word()? as usize;
    let mut static_samplers = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        static_samplers.push(StaticSampler {
            filter: r.word()?,
            address: [r.word()?, r.word()?, r.word()?],
            mip_lod_bias: f32::from_bits(r.word()?),
            max_anisotropy: r.word()?,
            comparison: r.word()?,
            border: r.word()?,
            min_lod: f32::from_bits(r.word()?),
            max_lod: f32::from_bits(r.word()?),
        });
    }
    let root_cbvs = r.list()?;
    let root_srvs = r.list()?;
    let root_uavs = r.list()?;
    let n = r.word()? as usize;
    let mut root_indexed_views = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        root_indexed_views.push(RootIndexedView {
            table_slot: u8::try_from(r.word()?).ok()?,
            constant_slot: u8::try_from(r.word()?).ok()?,
            constant_dword: r.word()?,
            byte_offset: r.word()?,
            shift: u8::try_from(r.word()?).ok().filter(|&s| s < 32)?,
        });
    }
    let n = r.word()? as usize;
    let mut half_views = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        half_views.push((u8::try_from(r.word()?).ok()?, r.word()?));
    }
    let half_accesses = r.word()?;
    let lds_meetings = [r.word()?, r.word()?];
    let n = r.word()? as usize;
    let mut constant_reads = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        constant_reads.push((u8::try_from(r.word()?).ok()?, r.word()?, r.word()?, r.word()?));
    }
    let n = r.word()? as usize;
    let mut slot_views = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        slot_views.push((u8::try_from(r.word()?).ok()?, r.word()?));
    }
    let packed_outputs = match r.word()? {
        0 => false,
        1 => true,
        _ => return None,
    };
    r.0.is_empty().then_some(HostShader {
        stage,
        dxil,
        user_data,
        samplers,
        static_samplers,
        root_cbvs,
        root_srvs,
        root_uavs,
        root_indexed_views,
        half_views,
        half_accesses,
        lds_meetings,
        constant_reads,
        slot_views,
        packed_outputs,
    })
}

#[cfg(test)]
pub(crate) fn stub_translation(tag: u8) -> HostShader {
    HostShader {
        stage: HwStage::Vs,
        dxil: vec![0x44, 0x58, 0x42, 0x43, tag],
        user_data: Vec::new(),
        samplers: Vec::new(),
        static_samplers: Vec::new(),
        root_cbvs: Vec::new(),
        root_srvs: Vec::new(),
        root_uavs: Vec::new(),
        root_indexed_views: Vec::new(),
        half_views: Vec::new(),
        half_accesses: 0,
        lds_meetings: [0, 0],
        constant_reads: Vec::new(),
        slot_views: Vec::new(),
        packed_outputs: false,
    }
}

/// A vertex or mesh program's translation with the 16-bit pairs unpacked (for a pipeline whose
/// pixel program is a replacement) is an entry of its own beside the program's translation and its
/// quad mask variant: the same container, translator and rules give three entries, each served
/// back as it was put, so a pipeline is never given the other form.
#[cfg(test)]
#[test]
fn a_translation_unpacked_is_an_entry_of_its_own() {
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("yotikz-shader-unpacked-{}-{unique}", std::process::id()));
    let cache = Cache::open(&dir).expect("open the cache");
    let ids = [Form::Plain, Form::QuadMasked, Form::Unpacked, Form::QuadMaskedUnpacked].map(|f| converter(f).0);
    let look = |id: &'static str, translate: &(dyn Fn() -> HostShader + Sync)| {
        cached(&cache, id, &[7; 32], true, false, &[0; 32], b"one producer", |_| Ok(translate())).expect("cached").dxil[4]
    };
    for (n, id) in ids.into_iter().enumerate() {
        assert_eq!(look(id, &|| stub_translation(n as u8)), n as u8, "{id}: another form's entry served");
    }
    for (n, id) in ids.into_iter().enumerate() {
        assert_eq!(look(id, &|| panic!("{id}: translated again")), n as u8, "{id}");
    }
    std::fs::remove_dir_all(dir).expect("remove the test cache");
}

/// Whether a translation exports its 16-bit pairs packed reads back from its entry as it was; an
/// entry whose flag is neither is not read.
#[cfg(test)]
#[test]
fn whether_the_outputs_are_packed_reads_back_from_an_entry() {
    for packed in [false, true] {
        let mut s = stub_translation(1);
        s.packed_outputs = packed;
        assert_eq!(decode(&encode(&s)).map(|d| d.packed_outputs), Some(packed));
    }
    let mut bytes = encode(&stub_translation(1));
    let flag = bytes.len() - 4;
    bytes[flag..].copy_from_slice(&2u32.to_le_bytes());
    assert!(decode(&bytes).is_none(), "a flag of 2 read");
}

/// The translator's switches as the translator's identity takes them ([`switches`]): each as it is
/// set, but `YOTIKZ_HALF_PAIRS` by the level it gives on the host (`yotikz_shader::switch_key`):
/// `1` on and `0` off on any host; unset, a value that is no setting and one that is no UTF-8 the
/// host's default (`half_pairs_on`, `hpairs::default_on`: on for an NVIDIA card outside Wine or
/// Proton, off elsewhere), here taken on and off. So
/// translations are shared by the settings that give one level, and never by two levels.
#[cfg(test)]
#[test]
fn the_half_pairs_switch_keys_translations_by_its_level() {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    let with = |name: &str, value: Option<OsString>, default_on: bool| {
        switches(|n: &str| if n == name { value.clone() } else { None }, default_on)
    };
    let half = |value: Option<&str>, default_on: bool| {
        with("YOTIKZ_HALF_PAIRS", value.map(OsString::from), default_on)
    };
    let on = half(Some("1"), true);
    let off = half(Some("0"), true);
    assert_ne!(on, off, "1 and 0");
    for (value, default_on, want, what) in [
        (Some("1"), false, &on, "1, default off"),
        (Some("0"), false, &off, "0, default off"),
        (Some(" 0 "), true, &off, "0 with spaces, default on"),
        (None, true, &on, "unset, default on"),
        (None, false, &off, "unset, default off"),
        (Some("maybe"), true, &on, "no setting, default on"),
        (Some("maybe"), false, &off, "no setting, default off"),
        (Some("Off"), true, &off, "off, default on"),
        (Some(" no "), true, &off, "no, default on"),
        (Some("yes"), false, &on, "yes, default off"),
        (Some("TRUE"), false, &on, "true, default off"),
    ] {
        assert_eq!(&half(value, default_on), want, "{what}");
    }
    // (a lone surrogate: no UTF-8, as `std::env::var` sees it, so the default)
    let not_utf8 = || Some(OsString::from_wide(&[0xD800]));
    assert_eq!(with("YOTIKZ_HALF_PAIRS", not_utf8(), true), on, "no UTF-8, default on");
    assert_eq!(with("YOTIKZ_HALF_PAIRS", not_utf8(), false), off, "no UTF-8, default off");
    // Every other switch as it is set (unset and `1` apart), whatever the default.
    for name in yotikz_shader::SWITCHES.iter().filter(|n| **n != "YOTIKZ_HALF_PAIRS") {
        for default_on in [true, false] {
            assert_ne!(with(name, None, default_on), with(name, Some("1".into()), default_on), "{name}");
        }
    }
}
