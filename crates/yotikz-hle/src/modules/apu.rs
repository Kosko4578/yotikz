//! The console's audio decoder (`xapu.dll`): Opus packets in, float PCM out.
//!
//! A title connects once for one kind of processing, gets a block of memory
//! for its packets and output, and then queues per-stream commands
//! (activate, process, reset, deactivate) and dequeues one result per
//! command; the order of results is the order of commands, and a result not
//! ready yet is the coprocessor's "pending" (titles poll for it).
//!
//! Commands run on two threads of ours (`super::audiowork`), each stream's
//! always on the same one, so a stream's commands run in their order; a
//! result is dequeued once it and every result before it are ready. Decoded
//! where they were queued, the packets took the title's streaming thread,
//! which a busy processor then left late. `YOTIKZ_AUDIO_ASYNC=0`: each
//! command runs when it is queued, its result ready at once.
#![allow(non_snake_case)]
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::alloc::Layout;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use opus_pure::OpusDecoder;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Threading::{CreateEventW, SetEvent};

use super::xasync::E_INVALIDARG;
use super::xgameruntime::{HRESULT, S_OK};
use crate::{HleModule, hle_export};

const E_NOTIMPL: HRESULT = 0x8000_4001_u32 as i32;
const E_OUTOFMEMORY: HRESULT = 0x8007_000E_u32 as i32;
const QUEUE_FULL: HRESULT = 0x8AC8_1000_u32 as i32;
/// No result yet, which titles poll for.
pub(crate) const PENDING_RESULTS: HRESULT = 0x8AC8_1001_u32 as i32;
const INVALID_COMMAND: HRESULT = 0x8AC8_1002_u32 as i32;
const INVALID_STREAM: HRESULT = 0x8AC8_1003_u32 as i32;
const ALREADY_ACTIVE: HRESULT = 0x8AC8_1005_u32 as i32;
const BAD_PACKET: HRESULT = 0x8AC8_1008_u32 as i32;

/// Processing kinds; only plain decoding is implemented.
const DECODE_OPUS: u32 = 1;

const ACTIVATE: u32 = 1;
const DEACTIVATE: u32 = 2;
const PROCESS: u32 = 3;
const NOTIFY: u32 = 4;
const RESET: u32 = 5;

/// Command option: signal the connection's event when the result is ready.
const SIGNAL: u32 = 1;
/// Connect options.
const DEINTERLEAVED_OUTPUT: u32 = 4;
const RESULT_EVENT: u32 = 8;

/// The longest Opus packet duration at 48 kHz (120 ms).
const MAX_FRAMES: usize = 5760;

#[repr(C)]
pub struct ConnectInput {
    process: u32,
    streams: u32,
    commands_per_stream: u32,
    memory: u32,
    frames_per_output: u32,
    options: u32,
}

#[repr(C)]
pub struct ConnectOutput {
    memory: *mut c_void,
    result_event: HANDLE,
}

/// What every command starts with, and what its result echoes.
#[repr(C, packed)]
#[derive(Clone, Copy)]
pub struct CommandId {
    kind: u32,
    stream: u32,
    sequence: u32,
    options: u32,
    context: u64,
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct Activate {
    id: CommandId,
    channels: u32,
    init_length: u32,
    init: *const c_void,
    start_pitch: f32,
    processing_length: u32,
    processing: *mut c_void,
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct Process {
    id: CommandId,
    pitch_ramp: f32,
    target_pitch: f32,
    first_frame: u32,
    frame_count: u32,
    input_length: u32,
    input: *const u8,
    output_length: u32,
    output: *mut u8,
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
pub struct ApuResult {
    id: CommandId,
    state: u32,
    state_data: u64,
    usec: u64,
    error: HRESULT,
    frames: u32,
    output_length: u32,
    output: *mut u8,
    pitch: f32,
    input_length: u32,
    input: *const u8,
}

// SAFETY: the raw pointers are title addresses carried through, never
// dereferenced after the result is made.
unsafe impl Send for ApuResult {}

pub struct Connection {
    memory: *mut u8,
    layout: Layout,
    event: HANDLE,
    options: u32,
    per_stream: u32,
    state: Mutex<State>,
    /// Each stream's decoder, taken by what runs its commands (a thread of
    /// ours, [`decoding`], or the queuing thread), with the state's lock not
    /// held.
    decoders: Vec<Mutex<Option<OpusDecoder>>>,
    /// Commands handed to a thread of ours and not yet run: the connection
    /// is not let go while any is.
    pending: AtomicU32,
}

struct State {
    /// Results not yet dequeued, per stream.
    queued: Vec<u32>,
    /// Every command's result not yet dequeued, in the order of the
    /// commands, by their numbers; `None` while its command runs.
    results: VecDeque<(u64, Option<ApuResult>)>,
    /// The next command's number.
    next: u64,
    commands: u32,
    dequeued: u32,
}

fn lock(c: &Connection) -> std::sync::MutexGuard<'_, State> {
    c.state.lock().unwrap_or_else(|e| e.into_inner())
}

pub extern "system" fn XApuConnect(
    input: *const ConnectInput,
    output: *mut ConnectOutput,
    handle: *mut *mut Connection,
) -> HRESULT {
    if input.is_null() || output.is_null() || handle.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: checked non-null.
    let input = unsafe { &*input };
    if !(1..=500).contains(&input.streams)
        || !(1..=16).contains(&input.commands_per_stream)
        || input.memory == 0
    {
        return E_INVALIDARG;
    }
    if input.process != DECODE_OPUS {
        // shortcut: rate conversion (decode-convert, PCM convert) is not
        // implemented; add a resampler if a title connects for it.
        tracing::warn!(
            process = input.process,
            "audio decoder: processing kind not implemented"
        );
        return E_NOTIMPL;
    }
    if input.frames_per_output != 0 {
        return E_INVALIDARG;
    }
    let Ok(layout) = Layout::from_size_align(input.memory as usize, 16) else {
        return E_INVALIDARG;
    };
    // SAFETY: non-zero size.
    let memory = unsafe { std::alloc::alloc_zeroed(layout) };
    if memory.is_null() {
        return E_OUTOFMEMORY;
    }
    let event = if input.options & RESULT_EVENT != 0 {
        // SAFETY: plain auto-reset event, no name.
        unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) }
    } else {
        std::ptr::null_mut()
    };
    let streams = input.streams as usize;
    tracing::debug!(
        streams,
        memory = input.memory,
        options = input.options,
        "audio decoder: connected"
    );
    let connection = Box::new(Connection {
        memory,
        layout,
        event,
        options: input.options,
        per_stream: input.commands_per_stream,
        state: Mutex::new(State {
            queued: vec![0; streams],
            results: VecDeque::new(),
            next: 0,
            commands: 0,
            dequeued: 0,
        }),
        decoders: (0..streams).map(|_| Mutex::new(None)).collect(),
        pending: AtomicU32::new(0),
    });
    // SAFETY: checked non-null.
    unsafe {
        output.write(ConnectOutput {
            memory: memory.cast(),
            result_event: event,
        });
        handle.write(Box::into_raw(connection));
    }
    S_OK
}

pub extern "system" fn XApuDisconnect(handle: *mut Connection) -> HRESULT {
    if handle.is_null() {
        return E_INVALIDARG;
    }
    // Not while a command of it runs on a thread of ours ([`decoding`]).
    {
        // SAFETY: made by `XApuConnect`, alive until let go below.
        let pending = unsafe { &(*handle).pending };
        let began = std::time::Instant::now();
        while pending.load(Ordering::Acquire) != 0 && began.elapsed() < std::time::Duration::from_secs(1) {
            std::thread::yield_now();
        }
        if pending.load(Ordering::Acquire) != 0 {
            tracing::warn!("audio decoder: disconnected with commands still running; its memory is kept");
            return S_OK;
        }
    }
    // SAFETY: made by `XApuConnect`; disconnected once.
    let connection = unsafe { Box::from_raw(handle) };
    if !connection.event.is_null() {
        // SAFETY: our event.
        unsafe { CloseHandle(connection.event) };
    }
    // SAFETY: allocated in `XApuConnect` with this layout.
    unsafe { std::alloc::dealloc(connection.memory, connection.layout) };
    S_OK
}

/// A command, as it runs.
#[derive(Clone, Copy)]
enum Work {
    /// With its channels.
    Activate(u32),
    Deactivate,
    Reset,
    Notify,
    Process(Process),
}

/// A command for a thread of ours ([`decoding`]): the connection, the
/// command's number and stream, what it does, its result as far as made, and
/// whether its result signals the connection's event.
struct Job {
    connection: usize,
    number: u64,
    stream: usize,
    work: Work,
    result: ApuResult,
    signal: bool,
}

// SAFETY: the raw pointers are title addresses the command carries, read by
// the decoding as they would be where it was queued.
unsafe impl Send for Job {}

/// The thread of ours that runs stream `stream`'s commands (two threads, a
/// stream always on the same one); `None` if none could be started.
fn decoding(stream: usize) -> Option<&'static std::sync::mpsc::Sender<Job>> {
    static THREADS: std::sync::OnceLock<Vec<std::sync::mpsc::Sender<Job>>> = std::sync::OnceLock::new();
    let threads = THREADS.get_or_init(|| {
        (0..2)
            .filter_map(|i| {
                let (send, receive) = std::sync::mpsc::channel::<Job>();
                super::audiowork::spawn(&format!("yotikz Opus decoder {i}"), move || {
                    for job in receive {
                        // SAFETY: a connection from `XApuConnect`, not let go
                        // while it has commands pending (`XApuDisconnect`).
                        let connection = unsafe { &*(job.connection as *const Connection) };
                        let mut result = job.result;
                        {
                            let mut decoder = connection.decoders[job.stream].lock().unwrap_or_else(|e| e.into_inner());
                            run(connection.options, &mut decoder, job.stream, job.work, &mut result);
                        }
                        ready(connection, job.number, result, job.signal);
                        connection.pending.fetch_sub(1, Ordering::Release);
                    }
                })?;
                Some(send)
            })
            .collect()
    });
    (!threads.is_empty()).then(|| &threads[stream % threads.len()])
}

/// Command `number`'s result is `result`: it can be dequeued once those
/// before it are; the connection's event is signalled if asked.
fn ready(connection: &Connection, number: u64, result: ApuResult, signal: bool) {
    {
        let mut state = lock(connection);
        // (A result is dequeued only once ready: the first not dequeued is
        // at or before this one.)
        let first = state.results.front().map_or(number, |r| r.0);
        if let Some(slot) = state.results.get_mut(number.wrapping_sub(first) as usize)
            && slot.0 == number
        {
            slot.1 = Some(result);
        }
    }
    if signal && !connection.event.is_null() {
        // SAFETY: our event.
        unsafe { SetEvent(connection.event) };
    }
}

/// Runs a command of stream `stream` on its decoder, into its result.
fn run(options: u32, decoder: &mut Option<OpusDecoder>, stream: usize, work: Work, result: &mut ApuResult) {
    match work {
        Work::Activate(channels) => {
            tracing::trace!(stream, channels, "Opus stream: activated");
            result.error = if decoder.is_some() {
                ALREADY_ACTIVE
            } else {
                match OpusDecoder::new(48_000, channels as usize) {
                    Ok(d) if (1..=2).contains(&channels) => {
                        *decoder = Some(d);
                        S_OK
                    }
                    _ => {
                        odd("Opus stream: activation refused", stream, format_args!("channels={channels}"));
                        E_INVALIDARG
                    }
                }
            };
        }
        Work::Deactivate => *decoder = None,
        Work::Reset => {
            if let Some(d) = decoder {
                let _ = d.reset_state();
            }
        }
        Work::Notify => {}
        Work::Process(command) => match decoder {
            Some(d) => process(d, options, &command, result),
            None => {
                odd("Opus stream: packet for a stream not active", stream, format_args!(""));
                result.error = INVALID_STREAM;
            }
        },
    }
}

pub extern "system" fn XApuEnqueueCommand(
    handle: *mut Connection,
    command: *const CommandId,
    total: *mut u32,
) -> HRESULT {
    if handle.is_null() || command.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: a connection from `XApuConnect`; every command starts with an id.
    let (connection, id) = unsafe { (&*handle, command.read_unaligned()) };
    let work = match id.kind {
        // SAFETY: an activate command is this struct.
        ACTIVATE => Work::Activate(unsafe { command.cast::<Activate>().read_unaligned() }.channels),
        DEACTIVATE => Work::Deactivate,
        RESET => Work::Reset,
        NOTIFY => Work::Notify,
        // SAFETY: a process command is this struct.
        PROCESS => Work::Process(unsafe { command.cast::<Process>().read_unaligned() }),
        _ => return INVALID_COMMAND,
    };
    let stream = id.stream as usize;
    let mut state = lock(connection);
    if stream >= connection.decoders.len() {
        return INVALID_STREAM;
    }
    if state.queued[stream] >= connection.per_stream {
        return QUEUE_FULL;
    }
    let result = ApuResult {
        id,
        state: 0,
        state_data: 0,
        usec: 0,
        error: S_OK,
        frames: 0,
        output_length: 0,
        output: std::ptr::null_mut(),
        pitch: 1.0,
        input_length: 0,
        input: std::ptr::null(),
    };
    let number = state.next;
    state.next += 1;
    state.queued[stream] += 1;
    state.commands = state.commands.wrapping_add(1);
    state.results.push_back((number, None));
    if !total.is_null() {
        // SAFETY: optional out parameter.
        unsafe { total.write(state.commands) };
    }
    drop(state);
    let signal = id.options & SIGNAL != 0;
    if super::audiowork::asynchronous()
        && let Some(send) = decoding(stream)
    {
        connection.pending.fetch_add(1, Ordering::AcqRel);
        let job = Job { connection: handle as usize, number, stream, work, result, signal };
        match send.send(job) {
            Ok(()) => return S_OK,
            Err(std::sync::mpsc::SendError(job)) => {
                connection.pending.fetch_sub(1, Ordering::AcqRel);
                drop(job);
            }
        }
    }
    // Here, at once (with no thread of ours, or `YOTIKZ_AUDIO_ASYNC=0`).
    let mut result = result;
    {
        let mut decoder = connection.decoders[stream].lock().unwrap_or_else(|e| e.into_inner());
        run(connection.options, &mut decoder, stream, work, &mut result);
    }
    ready(connection, number, result, signal);
    S_OK
}

/// Decodes one packet into the command's output buffer, keeping the frames
/// from `first_frame` on, at most `frame_count` of them.
fn process(decoder: &mut OpusDecoder, options: u32, command: &Process, result: &mut ApuResult) {
    let channels = decoder.channels();
    let (input, input_length) = (command.input, command.input_length);
    let (output, output_length) = (command.output, command.output_length);
    result.input = input;
    result.input_length = input_length;
    result.output = output;
    if input.is_null() || output.is_null() || input_length == 0 {
        result.error = E_INVALIDARG;
        return;
    }
    // SAFETY: the title's packet in its connection memory.
    let packet = unsafe { std::slice::from_raw_parts(input, input_length as usize) };
    let mut pcm = vec![0f32; MAX_FRAMES * channels];
    let decoded = match decoder.decode(packet, MAX_FRAMES, &mut pcm) {
        Ok(n) => n,
        Err(e) => {
            odd("Opus stream: packet did not decode", command.id.stream as usize, format_args!("bytes={input_length} {e:?}"));
            result.error = BAD_PACKET;
            return;
        }
    };
    let first = (command.first_frame as usize).min(decoded);
    let frames = (decoded - first)
        .min(command.frame_count as usize)
        .min(output_length as usize / (4 * channels));
    let kept = &pcm[first * channels..(first + frames) * channels];
    // SAFETY: the title's output buffer holds `output_length` bytes.
    let out = unsafe { std::slice::from_raw_parts_mut(output.cast::<f32>(), frames * channels) };
    if options & DEINTERLEAVED_OUTPUT != 0 && channels == 2 {
        for (i, frame) in kept.as_chunks::<2>().0.iter().enumerate() {
            (out[i], out[frames + i]) = (frame[0], frame[1]);
        }
    } else {
        out.copy_from_slice(kept);
    }
    result.frames = frames as u32;
    result.output_length = (frames * channels * 4) as u32;
    if frames == 0 {
        odd(
            "Opus stream: packet gave no frames",
            command.id.stream as usize,
            format_args!(
                "decoded={decoded} first_frame={} frame_count={} output_bytes={output_length}",
                { command.first_frame },
                { command.frame_count }
            ),
        );
    }
}

/// TEMPORARY (phone audio): the first few of each kind of Opus command that gives the title no
/// sound, which the title is otherwise told only by a result's error or length.
fn odd(what: &'static str, stream: usize, detail: std::fmt::Arguments) {
    static SAID: Mutex<Vec<(&'static str, u32)>> = Mutex::new(Vec::new());
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    let count = match said.iter_mut().find(|(w, _)| *w == what) {
        Some((_, n)) => n,
        None => {
            said.push((what, 0));
            &mut said.last_mut().expect("pushed").1
        }
    };
    *count += 1;
    if *count <= 20 || count.is_power_of_two() {
        tracing::debug!(stream, count = *count, "{what}: {detail}");
    }
}

pub extern "system" fn XApuDequeueResult(handle: *mut Connection, out: *mut ApuResult) -> HRESULT {
    if handle.is_null() || out.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: a connection from `XApuConnect`.
    let mut state = lock(unsafe { &*handle });
    // The first command's result, once ready.
    let Some(&(_, Some(result))) = state.results.front() else {
        return PENDING_RESULTS;
    };
    state.results.pop_front();
    let stream = result.id.stream as usize;
    state.queued[stream] -= 1;
    state.dequeued = state.dequeued.wrapping_add(1);
    // SAFETY: the title passes room for one result.
    unsafe { out.write_unaligned(result) };
    S_OK
}

pub extern "system" fn XApuGetResultCount(handle: *mut Connection, total: *mut u32) -> u32 {
    if handle.is_null() {
        return 0;
    }
    // SAFETY: a connection from `XApuConnect`.
    let state = lock(unsafe { &*handle });
    if !total.is_null() {
        // SAFETY: optional out parameter.
        unsafe { total.write(state.dequeued) };
    }
    // The results ready to dequeue: those ready before the first that is not.
    state.results.iter().take_while(|r| r.1.is_some()).count() as u32
}

pub(crate) fn module() -> HleModule {
    HleModule {
        name: "apu",
        dlls: &["xapu.dll"],
        exports: vec![
            hle_export!(XApuConnect),
            hle_export!(XApuDisconnect),
            hle_export!(XApuEnqueueCommand),
            hle_export!(XApuDequeueResult),
            hle_export!(XApuGetResultCount),
        ],
    }
}
