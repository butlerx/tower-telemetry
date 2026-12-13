//! Setting a span's OpenTelemetry parent only when something will use it.

use opentelemetry::Context;
use tracing::Span;
use tracing_opentelemetry::{OpenTelemetrySpanExt, SetParentError};

/// Makes the context `parent` returns the OpenTelemetry parent of `span`.
///
/// Calls `parent` only when an OpenTelemetry layer records `span`. With no
/// subscriber, a filtered-out span, or a subscriber without
/// `tracing-opentelemetry`'s layer, it skips the work (such as extracting
/// the caller's trace context from headers) and logs nothing.
///
/// `tracing-opentelemetry` keeps its layer's type private. So this checks for
/// the layer by setting an empty parent first, which only looks the layer up.
/// `parent` then replaces that empty parent before the span starts.
pub(crate) fn set_parent_with(span: &Span, kind: &str, parent: impl FnOnce() -> Context) {
    if span.is_disabled() {
        return;
    }
    if let Err(SetParentError::LayerNotFound | SetParentError::SpanDisabled) =
        span.set_parent(Context::new())
    {
        return;
    }
    if let Err(err) = span.set_parent(parent()) {
        tracing::debug!(error = %err, "could not set the {kind} span's parent");
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use opentelemetry::trace::{TraceContextExt, TracerProvider as _};
    use opentelemetry_sdk::trace::SdkTracerProvider;
    use tracing_subscriber::layer::SubscriberExt;

    use super::*;

    /// Runs `set_parent_with` on a fresh span and reports whether it built the parent.
    fn builds_parent() -> bool {
        let called = Cell::new(false);
        let span = tracing::info_span!("probe");
        set_parent_with(&span, "test", || {
            called.set(true);
            Context::new()
        });
        called.get()
    }

    #[test]
    fn skips_the_parent_without_a_subscriber() {
        assert!(!builds_parent());
    }

    #[test]
    fn skips_the_parent_without_an_opentelemetry_layer() {
        let subscriber = tracing_subscriber::registry();
        assert!(!tracing::subscriber::with_default(
            subscriber,
            builds_parent
        ));
    }

    #[test]
    fn sets_the_parent_with_an_opentelemetry_layer() {
        let provider = SdkTracerProvider::builder().build();
        let tracer = provider.tracer("test");
        let subscriber =
            tracing_subscriber::registry().with(tracing_opentelemetry::layer().with_tracer(tracer));
        tracing::subscriber::with_default(subscriber, || {
            let remote = provider.tracer("remote");
            let parent =
                Context::new().with_span(opentelemetry::trace::Tracer::start(&remote, "remote"));
            let trace_id = parent.span().span_context().trace_id();

            let span = tracing::info_span!("child");
            set_parent_with(&span, "test", || parent);
            assert_eq!(span.context().span().span_context().trace_id(), trace_id);
        });
    }
}
