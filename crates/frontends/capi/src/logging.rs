use crate::{error_codes, error_slot, DengjenFFIError, DengjenFFIResult};
use ffi_support::{call_with_result, ExternError};
use std::cell::Cell;
use std::ffi::{c_char, c_void, CString};
use std::fmt::{Debug, Write};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::subscriber::Interest;
use tracing::{Event, Level, Metadata, Subscriber};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};
use tracing_subscriber::registry::{LookupSpan, Registry};

pub const DENGJEN_LOG_ERROR: i32 = 1;
pub const DENGJEN_LOG_WARN: i32 = 2;
pub const DENGJEN_LOG_INFO: i32 = 3;
pub const DENGJEN_LOG_DEBUG: i32 = 4;
pub const DENGJEN_LOG_TRACE: i32 = 5;

const LEVELS: [(i32, Level); 5] = [
    (DENGJEN_LOG_ERROR, Level::ERROR),
    (DENGJEN_LOG_WARN, Level::WARN),
    (DENGJEN_LOG_INFO, Level::INFO),
    (DENGJEN_LOG_DEBUG, Level::DEBUG),
    (DENGJEN_LOG_TRACE, Level::TRACE),
];

pub type DengjenLogCallback = Option<
    extern "C" fn(
        level: i32,
        target: *const c_char,
        message: *const c_char,
        user_data: *mut c_void,
    ),
>;

type LogFn = extern "C" fn(i32, *const c_char, *const c_char, *mut c_void);

struct CallbackLayer {
    callback: LogFn,
    user_data: *mut c_void,
    max_level: Level,
}

// SAFETY: `user_data` is never dereferenced here; `libdengjenSetLogCallback` requires the host to
// make it usable from any thread.
unsafe impl Send for CallbackLayer {}
// SAFETY: as for `Send`; the other fields are immutable and `Sync`.
unsafe impl Sync for CallbackLayer {}

thread_local! {
    static IN_CALLBACK: Cell<bool> = const { Cell::new(false) };
}

struct Reentry;

impl Reentry {
    fn enter() -> Option<Self> {
        // Never build the guard when refusing entry: dropping it clears the flag.
        if IN_CALLBACK.replace(true) {
            None
        } else {
            Some(Reentry)
        }
    }
}

impl Drop for Reentry {
    fn drop(&mut self) {
        IN_CALLBACK.set(false);
    }
}

#[derive(Default)]
struct Text {
    message: String,
    fields: String,
}

impl Text {
    fn push(&mut self, field: &Field, value: std::fmt::Arguments<'_>) {
        // Writing to a `String` fails only if a value's own formatting does; keep what it wrote.
        if field.name() == "message" {
            let _ = self.message.write_fmt(value);
        } else {
            separate(&mut self.fields);
            let _ = write!(self.fields, "{}={value}", field.name());
        }
    }
}

impl Visit for Text {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.push(field, format_args!("{value}"));
    }

    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.push(field, format_args!("{value:?}"));
    }
}

#[derive(Default)]
struct SpanFields(String);

fn separate(text: &mut String) {
    if !text.is_empty() {
        text.push(' ');
    }
}

fn append(text: &mut String, part: &str) {
    if !part.is_empty() {
        separate(text);
        text.push_str(part);
    }
}

fn c_string(text: &str) -> Option<CString> {
    CString::new(text.replace('\0', "\u{fffd}")).ok()
}

fn message_of<S>(event: &Event<'_>, ctx: &Context<'_, S>) -> String
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    let mut text = Text::default();
    event.record(&mut text);
    let mut message = text.message;
    append(&mut message, &text.fields);
    for span in ctx.event_scope(event).into_iter().flatten() {
        append(&mut message, "in ");
        message.push_str(span.name());
        if let Some(SpanFields(fields)) = span.extensions().get::<SpanFields>() {
            if !fields.is_empty() {
                let _ = write!(message, "{{{fields}}}");
            }
        }
    }
    message
}

impl CallbackLayer {
    fn new(callback: LogFn, user_data: *mut c_void, max_level: Level) -> Self {
        Self {
            callback,
            user_data,
            max_level,
        }
    }

    /// Spans always pass, so that an event keeps the context of a span above `max_level`.
    fn wants(&self, metadata: &Metadata<'_>) -> bool {
        !metadata.is_event() || *metadata.level() <= self.max_level
    }

    fn deliver(&self, level: &Level, target: &str, message: &str) {
        let code = LEVELS.iter().find(|(_, known)| known == level);
        if let (Some((code, _)), Some(target), Some(message)) =
            (code, c_string(target), c_string(message))
        {
            (self.callback)(*code, target.as_ptr(), message.as_ptr(), self.user_data);
        }
    }
}

impl<S> Layer<S> for CallbackLayer
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn register_callsite(&self, metadata: &'static Metadata<'static>) -> Interest {
        if self.wants(metadata) {
            Interest::always()
        } else {
            Interest::never()
        }
    }

    fn enabled(&self, metadata: &Metadata<'_>, _ctx: Context<'_, S>) -> bool {
        self.wants(metadata)
    }

    fn on_new_span(&self, attrs: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        let mut text = Text::default();
        attrs.record(&mut text);
        if let Some(span) = ctx.span(id) {
            span.extensions_mut().insert(SpanFields(text.fields));
        }
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, ctx: Context<'_, S>) {
        let mut text = Text::default();
        values.record(&mut text);
        if let Some(span) = ctx.span(id) {
            if let Some(SpanFields(fields)) = span.extensions_mut().get_mut::<SpanFields>() {
                append(fields, &text.fields);
            }
        }
    }

    fn on_event(&self, event: &Event<'_>, ctx: Context<'_, S>) {
        let metadata = event.metadata();
        if !self.wants(metadata) {
            return;
        }
        if let Some(_reentry) = Reentry::enter() {
            let message = message_of(event, &ctx);
            self.deliver(metadata.level(), metadata.target(), &message);
        }
    }
}

fn register(
    callback: DengjenLogCallback,
    user_data: *mut c_void,
    max_level: i32,
) -> DengjenFFIResult<()> {
    let callback = callback.ok_or_else(|| DengjenFFIError::null_pointer("callback"))?;
    let (_, max_level) = LEVELS
        .into_iter()
        .find(|(code, _)| *code == max_level)
        .ok_or_else(|| {
            DengjenFFIError(
                error_codes::INVALID_CONFIGURATION,
                format!("unknown log level: {max_level}"),
            )
        })?;
    let layer = CallbackLayer::new(callback, user_data, max_level);
    tracing::subscriber::set_global_default(Registry::default().with(layer)).map_err(|error| {
        DengjenFFIError(
            error_codes::OPERATION_ERROR,
            format!("cannot register the log callback: {error}"),
        )
    })
}

/// Sends the library's `tracing` events at `max_level` (a `DENGJEN_LOG_*` value) or more severe to
/// `callback`. `target` names the source of the event; `message` is its text and fields, followed
/// by the spans enclosing it. Records that dependencies write through the `log` crate are not sent.
/// Without a callback the library writes no log output; Rust still prints a panic to stderr.
///
/// Succeeds once per process: the callback and `max_level` cannot be changed or removed. Fails with
/// `NULL_POINTER` for a null `callback`, `INVALID_CONFIGURATION` for an unknown `max_level`, and
/// `OPERATION_ERROR` if a callback or another Rust `tracing` subscriber is already installed.
///
/// The library calls `callback` from any of its threads, possibly concurrently. `target` and
/// `message` are valid only until it returns. It must not unwind or throw into the library, and
/// must not call libdengjen or wait for a thread that does. Events raised on its own thread while
/// it runs are dropped. One failure can produce several error events. Messages can contain file
/// paths.
///
/// # Safety
/// `callback` and `user_data` must stay valid, and usable from any thread, until the process exits.
/// `out_error` may be NULL; the call then does nothing. Otherwise it must be aligned, initialized,
/// writable and not accessed by anything else during the call.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenSetLogCallback(
    callback: DengjenLogCallback,
    user_data: *mut c_void,
    max_level: i32,
    out_error: *mut ExternError,
) {
    // SAFETY: the caller guarantees a non-null `out_error` is valid, per this function's `# Safety` doc.
    let Some(out_error) = (unsafe { error_slot(out_error) }) else {
        return;
    };
    call_with_result(out_error, move || register(callback, user_data, max_level))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CStr;
    use std::sync::Mutex;

    type Records = Mutex<Vec<(i32, String, String)>>;

    extern "C" fn record(
        level: i32,
        target: *const c_char,
        message: *const c_char,
        user_data: *mut c_void,
    ) {
        // SAFETY: `captured` passes a live `Records` as `user_data`.
        let records = unsafe { &*user_data.cast::<Records>() };
        // SAFETY: the layer passes NUL-terminated strings that outlive this call.
        let (target, message) = unsafe { (CStr::from_ptr(target), CStr::from_ptr(message)) };
        records.lock().unwrap().push((
            level,
            target.to_str().unwrap().to_owned(),
            message.to_str().unwrap().to_owned(),
        ));
    }

    fn captured(max_level: Level, emit: impl FnOnce()) -> Vec<(i32, String, String)> {
        let records = Records::default();
        let user_data = std::ptr::from_ref(&records).cast_mut().cast();
        let layer = CallbackLayer::new(record, user_data, max_level);
        tracing::subscriber::with_default(Registry::default().with(layer), emit);
        records.into_inner().unwrap()
    }

    #[test]
    fn delivers_level_target_and_message() {
        let records = captured(Level::WARN, || tracing::warn!(target: "t", "boom"));
        assert_eq!(records, [(DENGJEN_LOG_WARN, "t".into(), "boom".into())]);
    }

    #[test]
    fn appends_fields_and_enclosing_spans() {
        let records = captured(Level::ERROR, || {
            let _outer = tracing::info_span!("outer", path = "/a").entered();
            let _inner = tracing::info_span!("inner").entered();
            tracing::error!(code = 7, "boom");
        });
        assert_eq!(records[0].2, "boom code=7 in inner in outer{path=/a}");
    }

    #[test]
    fn drops_events_below_max_level() {
        let records = captured(Level::WARN, || {
            tracing::info!("info");
            tracing::debug!("debug");
            tracing::warn!("warn");
            tracing::error!("error");
        });
        let levels: Vec<i32> = records.iter().map(|record| record.0).collect();
        assert_eq!(levels, [DENGJEN_LOG_WARN, DENGJEN_LOG_ERROR]);
    }

    #[test]
    fn replaces_nul_bytes() {
        let records = captured(Level::WARN, || tracing::warn!("a\0b"));
        assert_eq!(records[0].2, "a\u{fffd}b");
    }
}
