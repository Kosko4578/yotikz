//! The console's audio DSP (`chad.dll`): streams that convolve blocks of
//! float samples with an impulse response (reverb), or run other block
//! transforms, on a coprocessor.
//!
//! A title connects once with a memory block for the DSP, activates
//! streams, and submits one command per block (gains, an input and an
//! output buffer). Activation hands back a status block whose second word is
//! the ticket of the last completed command and whose fourth is its result;
//! the title checks it one block later and treats a late command as an
//! overrun. Commands complete when submitted here.
//!
//! Mono convolutions of 1024-frame blocks are computed on the CPU ([`conv`]):
//! the only streams the title activates (one wet-only convolution on each
//! channel of its two reverb submixes; four 256-frame mixer blocks make one
//! command, gains 1 and 1, input and output apart). The impulse response is
//! the title's wave asset as stored, in the coprocessor's own layout:
//! 2048-float partitions of interleaved complex bins (a last partition
//! starting with the word 0xFFFFACE1 is a marker, not response), convolved
//! with a ring of the input blocks' spectra. The title's code computes no
//! transform, so the layout is read off the assets, not off the code.
//
// A convolution's command is computed on a thread of ours
// (`super::audiowork`), in the order commands come, from a copy of its input
// taken at the submission; its status says it completed once its output is
// written, well inside the block the title gives it. Computed where it was
// submitted, it took the title's mixer thread for a millisecond and more a
// block, and a busy processor then made the mixer late and the sound crackle.
// `YOTIKZ_AUDIO_ASYNC=0`: computed where it is submitted.
// shortcut: stereo and 512-frame convolutions, and the other block
// transforms, are not computed (the title activates none); their outputs
// are zeros.
#![allow(non_snake_case)]
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use super::xasync::E_INVALIDARG;
use super::xgameruntime::{HRESULT, S_OK};
use crate::{HleModule, hle_export};

const E_POINTER: HRESULT = 0x8000_4003_u32 as i32;
const E_OUTOFMEMORY: HRESULT = 0x8007_000E_u32 as i32;

const CONVOLUTION: u32 = 1;
/// Option bits that need a stereo stream, and one convolution refuses.
const STEREO_OPTIONS: u32 = 2 | 8;
const NOT_FOR_CONVOLUTION: u32 = 4;

pub struct Dsp {
    max_streams: u32,
    active: Mutex<u32>,
}

/// What activation describes.
#[repr(C, packed)]
pub struct StreamDesc {
    kind: u32,
    options: u32,
    frames: u32,
    channels: u32,
    ir_floats: u32,
    ir: *const f32,
}

/// The status block a stream's owner polls.
#[repr(C)]
pub struct Status {
    submitted: u32,
    completed: u32,
    reserved: u32,
    result: HRESULT,
}

pub struct Stream {
    dsp: *mut Dsp,
    frames: u32,
    channels: u32,
    status: Box<Status>,
    /// A mono convolution of 1024-frame blocks, computed here ([`conv`]);
    /// `None` for every other stream, whose output is silence. Taken by the
    /// thread that computes its commands ([`worker`]).
    conv: Option<Mutex<conv::Convolver>>,
    /// Commands handed to [`worker`] and not yet completed: the stream is
    /// not let go while any is.
    pending: AtomicU32,
}

/// One convolution's command for [`worker`]: the stream, a copy of its
/// input, its gains, the title's output buffer and its ticket.
struct Job {
    stream: usize,
    input: Box<[f32; conv::BLOCK]>,
    gains: [f32; 2],
    output: usize,
    ticket: u32,
}

/// The thread that computes the convolutions' commands, in the order they
/// come ([`super::audiowork`]); `None` if it could not be started.
fn worker() -> Option<&'static std::sync::mpsc::Sender<Job>> {
    static SEND: std::sync::OnceLock<Option<std::sync::mpsc::Sender<Job>>> = std::sync::OnceLock::new();
    SEND.get_or_init(|| {
        let (send, receive) = std::sync::mpsc::channel::<Job>();
        super::audiowork::spawn("yotikz audio DSP", move || {
            for job in receive {
                // SAFETY: a stream from `XDspActivate`, not let go while it
                // has commands pending (`XDspDeactivate`).
                let stream = unsafe { &*(job.stream as *const Stream) };
                if let Some(c) = &stream.conv {
                    // SAFETY: the title's output buffer holds one block of
                    // the stream, and the title reads it once the status
                    // says the command completed.
                    let output = unsafe { std::slice::from_raw_parts_mut(job.output as *mut f32, conv::BLOCK) };
                    c.lock().unwrap_or_else(|e| e.into_inner()).process(&job.input, job.gains, output);
                }
                complete(stream, job.ticket);
                stream.pending.fetch_sub(1, Ordering::Release);
            }
        })?;
        Some(send)
    })
    .as_ref()
}

/// Says command `ticket` of `stream` completed: its output is written.
fn complete(stream: &Stream, ticket: u32) {
    std::sync::atomic::fence(Ordering::Release);
    let status = std::ptr::from_ref::<Status>(&stream.status).cast_mut();
    // SAFETY: the status block is ours, read by title code on other
    // threads; written with whole words.
    unsafe {
        std::ptr::write_volatile(&raw mut (*status).result, S_OK);
        std::ptr::write_volatile(&raw mut (*status).completed, ticket);
    }
}

/// CPU convolution of mono 1024-frame blocks with a partitioned
/// frequency-domain impulse response.
pub mod conv {
    use std::sync::OnceLock;

    /// Frames in one block.
    pub const BLOCK: usize = 1024;
    /// The transform's size, and the floats in one impulse response
    /// partition (bins 0..1024, interleaved re/im).
    const N: usize = 2 * BLOCK;
    /// The first word of a trailing partition that is not response.
    const MARKER: u32 = 0xFFFF_ACE1;

    type C = (f32, f32);

    struct Fft {
        /// `(cos, sin)` of 2πk/N for k in 0..N/2.
        twiddles: Vec<C>,
        reversed: Vec<u32>,
    }

    fn fft() -> &'static Fft {
        static FFT: OnceLock<Fft> = OnceLock::new();
        FFT.get_or_init(|| {
            let bits = N.trailing_zeros();
            Fft {
                twiddles: (0..N / 2)
                    .map(|k| {
                        let a = 2.0 * std::f64::consts::PI * k as f64 / N as f64;
                        (a.cos() as f32, a.sin() as f32)
                    })
                    .collect(),
                reversed: (0..N as u32).map(|i| i.reverse_bits() >> (32 - bits)).collect(),
            }
        })
    }

    impl Fft {
        /// In place, unnormalized: forward with e^(-2πi kn/N), inverse
        /// with e^(+2πi kn/N).
        fn run(&self, buf: &mut [C], inverse: bool) {
            for i in 0..N {
                let j = self.reversed[i] as usize;
                if i < j {
                    buf.swap(i, j);
                }
            }
            let mut len = 2;
            while len <= N {
                let half = len / 2;
                let step = N / len;
                for start in (0..N).step_by(len) {
                    for j in 0..half {
                        let (c, s) = self.twiddles[j * step];
                        let (wr, wi) = if inverse { (c, s) } else { (c, -s) };
                        let (br, bi) = buf[start + j + half];
                        let t = (br * wr - bi * wi, br * wi + bi * wr);
                        let a = buf[start + j];
                        buf[start + j] = (a.0 + t.0, a.1 + t.1);
                        buf[start + j + half] = (a.0 - t.0, a.1 - t.1);
                    }
                }
                len *= 2;
            }
        }
    }

    /// [`Fft::run`], for the tests' reference.
    #[cfg(test)]
    pub(super) fn fft_for_tests(buf: &mut [C], inverse: bool) {
        fft().run(buf, inverse);
    }

    pub struct Convolver {
        /// The response's partitions, [`BLOCK`] bins each, their real and
        /// their imaginary parts apart (the products of every bin then go
        /// through the processor's vector units).
        ir_re: Vec<f32>,
        ir_im: Vec<f32>,
        /// The last `partitions` input spectra (bins 0..1024), the newest at
        /// `pos`, the parts apart as the response's.
        ring_re: Vec<f32>,
        ring_im: Vec<f32>,
        pos: usize,
        partitions: usize,
        work: Vec<C>,
        acc_re: Vec<f32>,
        acc_im: Vec<f32>,
    }

    impl Convolver {
        /// From the title's impulse response; `None` if it holds no whole
        /// partition of response.
        pub fn new(ir: &[f32]) -> Option<Self> {
            let mut partitions = ir.len() / N;
            if partitions > 0 && ir[(partitions - 1) * N].to_bits() == MARKER {
                partitions -= 1;
            }
            (partitions > 0).then(|| Self {
                ir_re: ir[..partitions * N].iter().step_by(2).copied().collect(),
                ir_im: ir[1..partitions * N].iter().step_by(2).copied().collect(),
                ring_re: vec![0.0; partitions * BLOCK],
                ring_im: vec![0.0; partitions * BLOCK],
                pos: 0,
                partitions,
                work: vec![(0.0, 0.0); N],
                acc_re: vec![0.0; BLOCK],
                acc_im: vec![0.0; BLOCK],
            })
        }

        /// One block: `output` is the convolution's newest 1024 samples,
        /// scaled by the gain ramping from `gains[0]` to `gains[1]`.
        pub fn process(&mut self, input: &[f32; BLOCK], gains: [f32; 2], output: &mut [f32]) {
            let fft = fft();
            let work = &mut self.work;
            for (w, &x) in work[..BLOCK].iter_mut().zip(input) {
                *w = (x, 0.0);
            }
            work[BLOCK..].fill((0.0, 0.0));
            fft.run(work, false);
            let at = self.pos * BLOCK;
            for (b, &(re, im)) in work[..BLOCK].iter().enumerate() {
                self.ring_re[at + b] = re;
                self.ring_im[at + b] = im;
            }

            // Each bin's sum in the same order as ever (by partition), the
            // bins side by side.
            self.acc_re.fill(0.0);
            self.acc_im.fill(0.0);
            for k in 0..self.partitions {
                let t = (self.pos + self.partitions - k) % self.partitions;
                let (xr, xi) = (&self.ring_re[t * BLOCK..][..BLOCK], &self.ring_im[t * BLOCK..][..BLOCK]);
                let (hr, hi) = (&self.ir_re[k * BLOCK..][..BLOCK], &self.ir_im[k * BLOCK..][..BLOCK]);
                for (((((are, aim), &xr), &xi), &hr), &hi) in
                    self.acc_re.iter_mut().zip(self.acc_im.iter_mut()).zip(xr).zip(xi).zip(hr).zip(hi)
                {
                    *are += xr * hr - xi * hi;
                    *aim += xr * hi + xi * hr;
                }
            }

            for b in 0..BLOCK {
                work[b] = (self.acc_re[b], self.acc_im[b]);
            }
            work[BLOCK] = (0.0, 0.0);
            for b in 1..BLOCK {
                work[N - b] = (self.acc_re[b], -self.acc_im[b]);
            }
            fft.run(work, true);

            let scale = 2.0 / N as f32;
            let [g0, g1] = gains;
            for (i, out) in output[..BLOCK].iter_mut().enumerate() {
                let g = g0 + (g1 - g0) * i as f32 / BLOCK as f32;
                *out = work[BLOCK + i].0 * scale * g;
            }
            self.pos = (self.pos + 1) % self.partitions;
        }
    }
}

/// One block of work.
#[repr(C)]
pub struct Command {
    gains: [f32; 2],
    input: *const f32,
    output: *mut f32,
    reserved: u64,
}

pub extern "system" fn XDspConnectWithMaximumStreamLimit(
    base: *mut c_void,
    base_length: u32,
    ir_seconds: u32,
    max_streams: u32,
    max_channels: u32,
    out: *mut *mut Dsp,
) -> HRESULT {
    if base.is_null()
        || !(0x1_0000..=0x1F40_0000).contains(&base_length)
        || ir_seconds > 0x80
        || max_streams > 0x100
        || max_channels > 2
    {
        return E_INVALIDARG;
    }
    if out.is_null() {
        return E_POINTER;
    }
    tracing::debug!(
        base_length,
        ir_seconds,
        max_streams,
        max_channels,
        "audio DSP: connected"
    );
    let dsp = Box::new(Dsp {
        max_streams,
        active: Mutex::new(0),
    });
    // SAFETY: checked non-null.
    unsafe { out.write(Box::into_raw(dsp)) };
    S_OK
}

pub extern "system" fn XDspDisconnect(dsp: *mut Dsp) -> HRESULT {
    if dsp.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: made by `XDspConnectWithMaximumStreamLimit`; disconnected
    // once, after its streams.
    drop(unsafe { Box::from_raw(dsp) });
    S_OK
}

fn valid(desc: &StreamDesc) -> bool {
    let (kind, options, frames, channels) = (desc.kind, desc.options, desc.frames, desc.channels);
    let shape = if kind == CONVOLUTION {
        (1..=2).contains(&channels)
            && matches!(frames, 0x200 | 0x400)
            && options & NOT_FOR_CONVOLUTION == 0
    } else {
        channels == 1 && matches!(frames, 0x200 | 0x400 | 0x800)
    };
    shape && (options & STEREO_OPTIONS == 0 || channels == 2)
}

pub extern "system" fn XDspActivate(
    dsp: *mut Dsp,
    desc: *const StreamDesc,
    status: *mut *const Status,
    stream: *mut *mut Stream,
) -> HRESULT {
    if status.is_null() || stream.is_null() {
        return E_POINTER;
    }
    if dsp.is_null() || desc.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: checked non-null; the title passes its description.
    let desc = unsafe { &*desc };
    if !valid(desc) {
        return E_INVALIDARG;
    }
    let (kind, options, frames, channels) = (desc.kind, desc.options, desc.frames, desc.channels);
    tracing::trace!(
        kind,
        options,
        frames,
        channels,
        "audio DSP stream: activated"
    );
    {
        // SAFETY: a connection from `XDspConnectWithMaximumStreamLimit`.
        let dsp = unsafe { &*dsp };
        let mut active = dsp.active.lock().unwrap_or_else(|e| e.into_inner());
        if *active >= dsp.max_streams {
            return E_OUTOFMEMORY;
        }
        *active += 1;
    }
    let conv = if kind == CONVOLUTION && channels == 1 && frames == conv::BLOCK as u32 {
        let (ir, ir_floats) = (desc.ir, desc.ir_floats);
        // SAFETY: the title's impulse response, `ir_floats` floats, read
        // (copied) here at activation as the hardware takes it.
        let ir = (!ir.is_null() && ir_floats != 0)
            .then(|| unsafe { std::slice::from_raw_parts(ir, ir_floats as usize) });
        ir.and_then(conv::Convolver::new)
    } else {
        None
    };
    let new = Box::new(Stream {
        dsp,
        conv: conv.map(Mutex::new),
        pending: AtomicU32::new(0),
        frames: desc.frames,
        channels: desc.channels,
        status: Box::new(Status {
            submitted: 0,
            completed: 0,
            reserved: 0,
            result: S_OK,
        }),
    });
    // SAFETY: checked non-null.
    unsafe {
        status.write(&*new.status);
        stream.write(Box::into_raw(new));
    }
    S_OK
}

pub extern "system" fn XDspDeactivate(stream: *mut Stream) -> HRESULT {
    if stream.is_null() {
        return E_INVALIDARG;
    }
    // Not while a command of it is being computed ([`worker`]).
    {
        // SAFETY: made by `XDspActivate`, alive until let go below.
        let pending = unsafe { &(*stream).pending };
        let began = std::time::Instant::now();
        while pending.load(Ordering::Acquire) != 0 && began.elapsed() < std::time::Duration::from_secs(1) {
            std::thread::yield_now();
        }
        if pending.load(Ordering::Acquire) != 0 {
            // Its worker is gone or stuck: the stream stays, unfreed.
            tracing::warn!("audio DSP stream: deactivated with commands still being computed; kept");
            return S_OK;
        }
    }
    // SAFETY: made by `XDspActivate`; deactivated once.
    let stream = unsafe { Box::from_raw(stream) };
    // SAFETY: the connection outlives its streams.
    let dsp = unsafe { &*stream.dsp };
    *dsp.active.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
    S_OK
}

/// A mono 1024-frame convolution's command is computed on a thread of ours
/// ([`worker`]), from a copy of its input, and its status says it completed
/// once it is; any other stream's (and every command with
/// `YOTIKZ_AUDIO_ASYNC=0`) completes at once, a convolution computed here
/// ([`conv`]), any other stream's output silence.
pub extern "system" fn XDspSubmitCommand(
    stream: *mut Stream,
    command: *const Command,
    ticket: *mut u32,
) -> HRESULT {
    if stream.is_null() || command.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: a stream from `XDspActivate`, the title's command.
    let (stream, command) = unsafe { (&mut *stream, &*command) };
    if stream.conv.is_some()
        && !command.output.is_null()
        && !command.input.is_null()
        && super::audiowork::asynchronous()
        && let Some(send) = worker()
    {
        // SAFETY: the title's input buffer holds one block of the stream.
        let input = Box::new(unsafe { *command.input.cast::<[f32; conv::BLOCK]>() });
        let status = &mut *stream.status;
        let next = status.submitted.wrapping_add(1);
        // SAFETY: the status block is read by title code on other threads.
        unsafe { std::ptr::write_volatile(&raw mut status.submitted, next) };
        stream.pending.fetch_add(1, Ordering::AcqRel);
        let job = Job {
            stream: std::ptr::from_ref::<Stream>(stream) as usize,
            input,
            gains: command.gains,
            output: command.output as usize,
            ticket: next,
        };
        if send.send(job).is_ok() {
            if !ticket.is_null() {
                // SAFETY: optional out parameter.
                unsafe { ticket.write(next) };
            }
            return S_OK;
        }
        // The worker is gone: computed here after all.
        stream.pending.fetch_sub(1, Ordering::AcqRel);
        // SAFETY: as above.
        unsafe { std::ptr::write_volatile(&raw mut (*stream.status).submitted, next.wrapping_sub(1)) };
    }
    if !command.output.is_null() {
        if let (Some(c), false) = (stream.conv.as_mut(), command.input.is_null()) {
            let c = c.get_mut().unwrap_or_else(|e| e.into_inner());
            // SAFETY: the title's input and output buffers each hold one
            // block of the stream (1024 mono frames) and are apart.
            let (input, output) = unsafe {
                (
                    &*command.input.cast::<[f32; conv::BLOCK]>(),
                    std::slice::from_raw_parts_mut(command.output, conv::BLOCK),
                )
            };
            c.process(input, command.gains, output);
        } else {
            let samples = (stream.frames * stream.channels) as usize;
            // SAFETY: the title's output buffer holds one block of the stream.
            unsafe { std::ptr::write_bytes(command.output, 0, samples) };
        }
    }
    // The output is written before the status says the command completed.
    std::sync::atomic::fence(std::sync::atomic::Ordering::Release);
    let status = &mut *stream.status;
    let next = status.submitted.wrapping_add(1);
    // SAFETY: the status block is read by title code on other threads.
    unsafe {
        std::ptr::write_volatile(&mut status.submitted, next);
        std::ptr::write_volatile(&mut status.result, S_OK);
        std::ptr::write_volatile(&mut status.completed, next);
    }
    if !ticket.is_null() {
        // SAFETY: optional out parameter.
        unsafe { ticket.write(next) };
    }
    S_OK
}

pub(crate) fn module() -> HleModule {
    HleModule {
        name: "dsp",
        dlls: &["chad.dll"],
        exports: vec![
            hle_export!(XDspConnectWithMaximumStreamLimit),
            hle_export!(XDspDisconnect),
            hle_export!(XDspActivate),
            hle_export!(XDspDeactivate),
            hle_export!(XDspSubmitCommand),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::conv::{BLOCK, Convolver};

    /// The convolution as it was computed before the parts were apart: the
    /// same sums in the same order, on interleaved spectra.
    fn reference(ir: &[f32], blocks: &[[f32; BLOCK]], gains: [f32; 2]) -> Vec<Vec<f32>> {
        const N: usize = 2 * BLOCK;
        let partitions = ir.len() / N;
        let mut ring = vec![0.0f32; partitions * N];
        let mut pos = 0;
        let mut out = Vec::new();
        for input in blocks {
            let mut work: Vec<(f32, f32)> = input.iter().map(|&x| (x, 0.0)).chain(std::iter::repeat_n((0.0, 0.0), BLOCK)).collect();
            super::conv::fft_for_tests(&mut work, false);
            for (b, &(re, im)) in work[..BLOCK].iter().enumerate() {
                ring[pos * N + 2 * b] = re;
                ring[pos * N + 2 * b + 1] = im;
            }
            let mut acc = vec![(0.0f32, 0.0f32); BLOCK];
            for k in 0..partitions {
                let t = (pos + partitions - k) % partitions;
                let (x, h) = (&ring[t * N..][..N], &ir[k * N..][..N]);
                for (b, a) in acc.iter_mut().enumerate() {
                    let (xr, xi, hr, hi) = (x[2 * b], x[2 * b + 1], h[2 * b], h[2 * b + 1]);
                    a.0 += xr * hr - xi * hi;
                    a.1 += xr * hi + xi * hr;
                }
            }
            work[..BLOCK].copy_from_slice(&acc);
            work[BLOCK] = (0.0, 0.0);
            for b in 1..BLOCK {
                work[N - b] = (acc[b].0, -acc[b].1);
            }
            super::conv::fft_for_tests(&mut work, true);
            let scale = 2.0 / N as f32;
            out.push(
                (0..BLOCK)
                    .map(|i| work[BLOCK + i].0 * scale * (gains[0] + (gains[1] - gains[0]) * i as f32 / BLOCK as f32))
                    .collect(),
            );
            pos = (pos + 1) % partitions;
        }
        out
    }

    #[test]
    fn convolution_unchanged_with_the_parts_apart() {
        let mut seed = 0x1234_5678u32;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed as f32 / u32::MAX as f32) * 2.0 - 1.0
        };
        let partitions = 40;
        // The response, with the trailing marker partition the title's assets have.
        let mut ir: Vec<f32> = (0..partitions * 2 * BLOCK).map(|_| next() * 0.01).collect();
        let mut marker = vec![0.0f32; 2 * BLOCK];
        marker[0] = f32::from_bits(0xFFFF_ACE1);
        ir.extend(marker);
        let blocks: Vec<[f32; BLOCK]> = (0..50).map(|_| std::array::from_fn(|_| next())).collect();
        let gains = [0.75, 1.0];
        let want = reference(&ir[..partitions * 2 * BLOCK], &blocks, gains);
        let mut c = Convolver::new(&ir).expect("a response");
        for (input, want) in blocks.iter().zip(&want) {
            let mut got = vec![0.0f32; BLOCK];
            c.process(input, gains, &mut got);
            assert!(got.iter().zip(want).all(|(a, b)| a.to_bits() == b.to_bits()), "a block differs");
        }
    }
}
