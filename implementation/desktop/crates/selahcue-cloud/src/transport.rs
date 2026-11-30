//! The HTTP transport seam. The client depends on this trait, not on any concrete
//! network library, so tests inject a deterministic [`crate::mock::MockTransport`]
//! and the production build injects [`ReqwestTransport`] (behind the `http` feature).
//!
//! # Convention: an error branch lands with its no-echo assertion in the same commit
//!
//! Response bodies are attacker-influenced, and on at least one real provider a 401 body
//! contains a partially-masked copy of the API key that was sent. So no error raised anywhere in
//! this crate may quote a response body. That is a property of *every* branch, and it has now
//! been rediscovered three times in one review cycle, each time on a branch or fixture that
//! existed before its pin did:
//!
//! - status arms that had no captured fixture, so the sweep never reached them;
//! - a fixture that could drift until it no longer contained the markers asserted absent;
//! - a **newly added** branch — the timeout returns below — born unpinned.
//!
//! The rule that stops a fourth: **when you add an error branch, add its no-echo assertion in
//! the same commit.** Not in the same PR, not "when the file is next open" — the same commit,
//! because every instance so far is a gap that opened between writing the branch and getting
//! round to pinning it.

/// A minimal HTTP response: status code + raw body text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

/// A transport-level failure (no HTTP response was obtained): DNS/TLS/connection/
/// timeout. Distinct from an HTTP error *status*, which arrives as an [`HttpResponse`]
/// with a non-2xx `status`. The message never contains request bodies or secrets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransportError(pub String);

impl core::fmt::Display for TransportError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for TransportError {}

/// Closed categories that may add fixed text to the immediate local fallback notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DegradedNoteReason {
    TransportUnavailable,
    ClientSetupFailed,
    NoTrustedCertificates,
    CertificateRejected,
}

impl DegradedNoteReason {
    pub fn canonical_message(self) -> &'static str {
        match self {
            Self::TransportUnavailable => "cloud transport unavailable",
            Self::ClientSetupFailed => "cloud HTTP client setup failed",
            Self::NoTrustedCertificates => "cloud TLS trust store empty",
            Self::CertificateRejected => "cloud TLS certificate rejected",
        }
    }

    /// Only complete canonical messages may select a more specific reason.
    pub fn from_transport_message(message: &str) -> Self {
        for reason in [
            Self::ClientSetupFailed,
            Self::NoTrustedCertificates,
            Self::CertificateRejected,
        ] {
            if message == reason.canonical_message() {
                return reason;
            }
        }
        Self::TransportUnavailable
    }

    pub fn notice_reason(self) -> Option<&'static str> {
        match self {
            Self::TransportUnavailable => None,
            Self::ClientSetupFailed => Some("The cloud connection could not be initialized."),
            Self::NoTrustedCertificates => {
                Some("No trusted certificates could be loaded from this computer.")
            }
            Self::CertificateRejected => Some("The cloud service's TLS certificate was rejected."),
        }
    }
}

/// Refuse an invalid or non-HTTPS hosted endpoint without retaining or quoting its input.
/// Used at both the operator configuration and licensing construction boundaries.
pub fn require_https_base_url(base_url: &str) -> Result<(), TransportError> {
    let valid =
        url::Url::parse(base_url).is_ok_and(|url| url.scheme() == "https" && url.host().is_some());
    if valid {
        Ok(())
    } else {
        Err(TransportError(
            "hosted base URL must be an HTTPS URL".into(),
        ))
    }
}

/// The explicit test seam: HTTPS, or HTTP whose parsed host is loopback only.
/// This never resolves DNS or treats a loopback-looking domain suffix as an IP address.
pub fn require_loopback_test_url(base_url: &str) -> Result<(), TransportError> {
    let valid = url::Url::parse(base_url).is_ok_and(|url| {
        url.scheme() == "https" && url.host().is_some()
            || url.scheme() == "http"
                && match url.host() {
                    Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
                    Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
                    Some(url::Host::Domain(host)) => host == "localhost",
                    None => false,
                }
    });
    if valid {
        Ok(())
    } else {
        Err(TransportError(
            "test URL must use HTTPS or HTTP on a loopback host".into(),
        ))
    }
}

/// A blocking HTTP transport. Blocking (not async) keeps the seam simple and the core
/// deterministic; callers run it off any UI/render thread (the operator command is
/// `async` and offloads it). Implementations must not log request bodies or the bearer.
pub trait HttpTransport {
    /// POST a JSON `body` to `url`, optionally with a bearer token.
    fn post_json(
        &self,
        url: &str,
        body: &str,
        bearer: Option<&str>,
    ) -> Result<HttpResponse, TransportError>;

    /// GET `url`, optionally with a bearer token.
    fn get(&self, url: &str, bearer: Option<&str>) -> Result<HttpResponse, TransportError>;
}

/// The default and maximum allowed response body size for the production transport.
///
/// **This is the bound that actually holds.** A cap applied after the body is in hand
/// bounds *parsing*, not memory: by then an unbounded read has already allocated
/// whatever the peer chose to send. `reqwest`'s `text()` reads to end-of-stream, so a
/// hostile or malfunctioning server could hand us gigabytes before any check ran.
/// Reading through `Read::take` refuses at the socket instead.
///
/// Set above the parse-side caps so the two do not collide: a body between the parse cap
/// and this one is still *read*, and then refused by the parser with a precise error,
/// which is a better diagnostic than a truncated read.
pub const MAX_TRANSPORT_RESPONSE_BYTES: usize = 4 * 1024 * 1024;

/// The production transport over `reqwest` 0.13 (blocking, rustls). Compiled only with
/// the `http` feature so the default workspace build/tests stay light and offline.
///
/// # TLS posture (owner decision 2026-10-24, DEC-019, ClickUp 17tnw2b9ax2)
///
/// - **Trust roots are the operating system's store**, through `rustls-platform-verifier`
///   (reqwest 0.13's own default). There is no bundled Mozilla root set in this client, so a
///   root the operating system trusts *for this user* is a root this client trusts. That
///   includes a TLS-inspecting (man-in-the-middle) root. Getting one in needs no administrator
///   rights: on macOS a standard user can mark a root "Always Trust" in their own login keychain
///   (user-domain trust settings), on Windows a user can add a root to the current-user store
///   (after a confirmation dialog), and on Linux and the BSDs `SSL_CERT_FILE` and `SSL_CERT_DIR`
///   REPLACE the system bundle for the process (rustls-native-certs 0.8.4, `lib.rs`
///   `load_native_certs`: when either is set it is used exclusively). The macOS and Windows
///   mechanisms are the platform's documented behaviour and were not exercised here. This is a
///   same-user vector, not a privilege escalation, and `tests/test_tls_system_store_linux.rs`
///   uses exactly the Linux mechanism.
/// - **`ring` is the only crypto provider.** reqwest's own `rustls` feature would add aws-lc-rs;
///   we use `rustls-no-provider` and install ring ourselves ([`ensure_crypto_provider`]). A client
///   built before a provider is installed panics, so every constructor goes through it.
/// - **A machine with no usable roots fails closed.** On Linux the verifier reads the CA bundle
///   through `rustls-native-certs`; when it finds none, building the client fails with
///   a typed no-roots error, and [`ReqwestTransport::new`] returns the fixed empty-store
///   [`TransportError`]. It never falls back to trusting everything, and the message
///   carries no request data. Run: on a macOS host and in a Debian bookworm arm64 container
///   (`tests/test_tls_system_store_linux.rs`). Not run: Windows and the ubuntu CI runner. macOS
///   and Windows use the system verifier APIs, which have no such load step. A consequence for
///   anyone running the tests on a Linux host with no CA bundle: every test that calls `new()`
///   fails, including the plaintext loopback ones, because `new()` itself errors by design.
/// - **Revocation is now checked, where the old bundled-roots client checked none.** Observed on
///   macOS: a revoked certificate is refused (cause "Revoked"); Linux accepted it. From the
///   verifier's source (`windows.rs`, around lines 461-469, not run): on Windows the end
///   certificate is checked online with a 10 s URL-retrieval budget and accepted if no answer
///   arrives. The checks send OCSP/CRL requests from the user's machine to the CA's responder
///   (no user data, but the CA learns which certificate is being checked) and are an extra source
///   of latency. Whether a network that silently drops port 80 pushes a handshake past
///   [`CONNECT_TIMEOUT_SECS`] is unverified.
/// - **Certificates are checked, not skipped**: an unknown signer, a wrong name and an expired
///   certificate are each refused before a single request byte is written. Pinned in
///   `transport/tls_tests.rs`.
///
/// # First-hop HTTPS (ClickUp 17tnw2b9dnu)
///
/// Ordinary requests must use HTTPS before any body or bearer is attached, with a fixed
/// data-free configuration error. The builder also sets `https_only(true)`. Only the explicit
/// [`ReqwestTransport::new_for_loopback_tests`] seam admits HTTP, and only to parsed loopback
/// hosts; normal application wiring never selects it. TLS trust and redirects are unchanged.
///
/// # Redirect posture (ClickUp 17tnw2b9aaz)
///
/// **Redirects are never followed.** A 3xx is returned to the caller as an ordinary
/// [`HttpResponse`] carrying that status, and the `Location` it names is never requested.
///
/// *Why.* reqwest's default policy follows up to ten redirects, and on a 307 or 308 it replays the
/// request BODY to the new location. It strips `Authorization` and cookies when the host, port or
/// scheme changes, but never the body, and the body is where this app's credentials travel: the account
/// password (`POST /v1/sessions`), the enrollment key (`POST /v1/activations`) and the sermon
/// transcript (`POST /v1/notes:generate`). It also adds a `Referer` naming the URL it came from.
/// Measured: a loopback server that answered a POST with a 307 to another port received the whole
/// JSON body, and the replayed request carried the origin URL as its `Referer`.
///
/// *Why that is safe for every consumer.* Each consumer calls a URL built from a configured base
/// and a fixed path, and the service answers there directly; none depends on a redirect. The
/// consumers are the hosted SelahCue API (licensing sign-in and activation, notes, quota) and the
/// direct OpenAI note provider (developer builds only). Cloud transcription (Deepgram) does not
/// use this transport at all: `selahcue-stt-cloud` opens its own WebSocket and has no dependency
/// on this crate. If a consumer ever needs a redirect, that is a decision for that consumer, made
/// per call and reviewed as its own change, not a default to turn back on here.
///
/// *What the callers see.* A 3xx reaches each client as a non-2xx response and is classified like
/// any other non-2xx response, in the client's own fixed wording, with nothing of the response
/// quoted. `selahcue-licensing` parses a non-2xx body as the API's error envelope first (a coded
/// envelope gives that code's failure) and otherwise reports `UnexpectedStatus(n)`; the hosted
/// notes client reports `Malformed("unexpected status n")`, plus a reason code when the body
/// carries one from its closed list; the OpenAI provider reports `Malformed("unexpected provider
/// status n")`. [`HttpResponse`] carries no headers, so the `Location` (which can hold a token in
/// its query) never leaves the transport. The redirect's own body is read under the same
/// [`MAX_TRANSPORT_RESPONSE_BYTES`] cap as any other.
///
/// *One exception to "a 3xx arrives as a status".* A `Location` of 1 MiB or more, or one holding
/// a control byte, makes hyper reject the response head, so the caller gets a [`TransportError`]
/// ("message head is too large", "invalid HTTP header parsed") instead of the 3xx status (QA
/// measured both). The target is still never contacted. For hosted notes a `TransportError` is
/// the transport-class failure, so it takes the degrade-to-local-draft path rather than the
/// visible `Malformed` error an ordinary 3xx gives.
///
/// Pinned by `tests/test_redirect_credentials.rs` and `tests/test_redirect_limit.rs`.
#[cfg(feature = "http")]
pub struct ReqwestTransport {
    client: reqwest::blocking::Client,
    loopback_http_for_tests: bool,
    max_response_bytes: usize,
}

/// Ceiling on the TCP/TLS connect phase alone.
///
/// A pure improvement with no trade-off: it can only make a failure *faster*, never abort
/// valid work, because no legitimate connect takes ten seconds. It exists so the common
/// case — an unreachable host, a church that has lost its uplink mid-service — reports in
/// ten seconds rather than sitting on the full request budget.
#[cfg(feature = "http")]
pub const CONNECT_TIMEOUT_SECS: u64 = 10;

/// Ceiling on the whole request: connect, send, and body read.
///
/// **Measured, not guessed.** Four live runs of a realistic 7,165-word sermon (a ~45-minute
/// service) through the shipped prompt took **15.3s, 16.5s, 16.8s and 17.3s**. Latency is
/// dominated by *output* length, which the schema bounds, rather than by transcript length —
/// so it does not grow with the sermon the way one would expect.
///
/// At 30s that was only ~1.7-2x headroom, and every one of those measurements came from a fast
/// connection to an unloaded API. 60s is chosen on the **asymmetry of the two failures**, not
/// on the numbers: crossing the cap costs a real church its notes on a slow day, while an
/// over-long cap costs only that a genuine hang reports in 60s instead of 30s. With
/// [`CONNECT_TIMEOUT_SECS`] at 10s the common unreachable case never approaches either.
///
/// This bound is real and is exercised: a peer that completes the handshake and then says
/// nothing, and a peer that sends headers and stalls before the body, were both measured
/// against stalling TCP servers and both fail at the deadline rather than hanging. The second
/// case matters most — the body read is a hand-rolled `Read::take(..).read_to_end(..)` in
/// [`read_capped`], not `reqwest`'s own `text()`, so that the client deadline still covers it
/// was worth measuring rather than assuming.
#[cfg(feature = "http")]
pub const REQUEST_TIMEOUT_SECS: u64 = 60;

/// How this process came to have a rustls crypto provider; see [`ensure_crypto_provider`].
#[cfg(feature = "http")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CryptoProviderInstall {
    /// Nothing was installed, so this call installed `ring` as the process default.
    InstalledRing,
    /// A default provider was already installed by someone else (in this workspace only
    /// `selahcue-stt-cloud`'s Deepgram transport does that; `selahcue-lan` builds its configs with
    /// `builder_with_provider` and never installs a default). It is **kept, never replaced**, and
    /// not inspected: reqwest uses whichever default is installed. In this workspace that can only be `ring`, because
    /// `scripts/import_guards.sh` refuses any lock file that contains aws-lc.
    AlreadyInstalled,
}

/// Install `ring` as rustls' process-wide crypto provider, once, and say how it came about.
///
/// reqwest 0.13's `rustls-no-provider` feature builds no provider of its own and **panics at
/// `Client` construction** when none is installed, so every [`ReqwestTransport`] constructor
/// calls this first. It is idempotent and safe to call from any number of threads: the first
/// caller does the work, concurrent callers wait for it, and every caller gets the same answer
/// (the outcome of that first install, not a fresh probe). `install_default` returns `Err` when
/// a provider is already installed; that is success for our purposes and is reported as
/// [`CryptoProviderInstall::AlreadyInstalled`] rather than treated as a failure or, worse,
/// replaced.
#[cfg(feature = "http")]
pub fn ensure_crypto_provider() -> CryptoProviderInstall {
    static OUTCOME: std::sync::OnceLock<CryptoProviderInstall> = std::sync::OnceLock::new();
    *OUTCOME.get_or_init(
        || match rustls::crypto::ring::default_provider().install_default() {
            Ok(()) => CryptoProviderInstall::InstalledRing,
            Err(_already_installed) => CryptoProviderInstall::AlreadyInstalled,
        },
    )
}

#[cfg(feature = "http")]
pub(crate) enum HttpFailurePhase {
    Build,
    Send,
}

#[cfg(feature = "http")]
pub(crate) fn reqwest_transport_error(
    error: &reqwest::Error,
    phase: HttpFailurePhase,
) -> TransportError {
    TransportError(
        classify_http_failure(error, phase)
            .canonical_message()
            .into(),
    )
}

#[cfg(feature = "http")]
fn classify_http_failure(
    error: &(dyn std::error::Error + 'static),
    phase: HttpFailurePhase,
) -> DegradedNoteReason {
    let mut node = error;
    // Bound source inspection and never format the underlying error or its causes.
    for depth in 0..8 {
        match node.downcast_ref::<rustls::Error>() {
            Some(rustls::Error::InvalidCertificate(_)) => {
                return DegradedNoteReason::CertificateRejected;
            }
            // The locked rustls-platform-verifier reports empty native roots this way.
            Some(rustls::Error::General(message))
                if message == "No CA certificates were loaded from the system" =>
            {
                return DegradedNoteReason::NoTrustedCertificates;
            }
            _ => {}
        }
        if depth == 7 {
            break;
        }
        // io::Error::source can skip the actual error wrapped by io::Error::new.
        let next = node
            .downcast_ref::<std::io::Error>()
            .and_then(std::io::Error::get_ref)
            .map(|inner| inner as &(dyn std::error::Error + 'static))
            .or_else(|| node.source());
        match next {
            Some(source) => node = source,
            None => break,
        }
    }
    match phase {
        HttpFailurePhase::Build => DegradedNoteReason::ClientSetupFailed,
        HttpFailurePhase::Send => DegradedNoteReason::TransportUnavailable,
    }
}

#[cfg(feature = "http")]
impl ReqwestTransport {
    /// A transport that is bounded at both the connect phase and the whole request, so a
    /// stalling peer always fails rather than hanging the caller. Trusts the operating
    /// system's certificate store and nothing else (see the type documentation).
    pub fn new() -> Result<Self, TransportError> {
        Self::new_with_response_limit(MAX_TRANSPORT_RESPONSE_BYTES)
    }

    /// Apply a tighter byte limit to this client's response reads for both GET and POST.
    pub fn new_with_response_limit(max_bytes: usize) -> Result<Self, TransportError> {
        if !(1..=MAX_TRANSPORT_RESPONSE_BYTES).contains(&max_bytes) {
            return Err(TransportError(format!(
                "response limit must be between 1 and {MAX_TRANSPORT_RESPONSE_BYTES} bytes"
            )));
        }
        let mut transport = Self::build(&[])?;
        transport.max_response_bytes = max_bytes;
        Ok(transport)
    }

    /// Explicit test transport for local HTTP fixture servers. Every request still validates
    /// its parsed host: non-loopback HTTP is refused, HTTPS keeps ordinary TLS verification,
    /// and redirects are never followed. Normal application wiring must use [`Self::new`].
    pub fn new_for_loopback_tests() -> Result<Self, TransportError> {
        let mut transport = Self::from_builder(Self::shipped_builder(&[]).https_only(false))?;
        transport.loopback_http_for_tests = true;
        Ok(transport)
    }

    fn require_request_url(&self, url: &str) -> Result<(), TransportError> {
        if self.loopback_http_for_tests {
            require_loopback_test_url(url)
        } else {
            require_https_base_url(url)
        }
    }

    /// The one place a production client is built. `extra_roots` is always empty in production;
    /// the TLS tests pass a throwaway CA so that "signed by a root we were given" can be exercised
    /// against the real client. The function is private and its only non-test caller is
    /// [`ReqwestTransport::new`] passing `&[]`, so no release code path can widen the trust set.
    fn build(extra_roots: &[reqwest::Certificate]) -> Result<Self, TransportError> {
        Self::from_builder(Self::shipped_builder(extra_roots))
    }

    /// The builder `build` uses: the shipped timeouts, [`CONNECT_TIMEOUT_SECS`] and
    /// [`REQUEST_TIMEOUT_SECS`], applied by [`ReqwestTransport::configured_builder`]. A separate
    /// function so a test can read back what `build` configures (the `Debug` text of a reqwest
    /// builder carries both timeouts) instead of trusting that the constants were passed on.
    fn shipped_builder(extra_roots: &[reqwest::Certificate]) -> reqwest::blocking::ClientBuilder {
        Self::configured_builder(
            extra_roots,
            std::time::Duration::from_secs(CONNECT_TIMEOUT_SECS),
            std::time::Duration::from_secs(REQUEST_TIMEOUT_SECS),
        )
    }

    /// The client builder before `.build()`, with the two timeouts as arguments so a test can prove
    /// they take effect without waiting ten or sixty seconds.
    fn configured_builder(
        extra_roots: &[reqwest::Certificate],
        connect_timeout: std::time::Duration,
        timeout: std::time::Duration,
    ) -> reqwest::blocking::ClientBuilder {
        let mut builder = reqwest::blocking::Client::builder()
            .https_only(true)
            .connect_timeout(connect_timeout)
            .timeout(timeout)
            // NEVER follow a redirect: see "Redirect posture" on the type. The default policy
            // follows ten and replays a 307/308 request body, which is the credential, to
            // whichever host the response names.
            .redirect(reqwest::redirect::Policy::none());
        if !extra_roots.is_empty() {
            builder = builder.tls_certs_merge(extra_roots.iter().cloned());
        }
        builder
    }

    /// Install the crypto provider, then build. Reqwest 0.13 with `rustls-no-provider` panics at
    /// this point if no provider is installed, so nothing builds a client without going through here.
    fn from_builder(builder: reqwest::blocking::ClientBuilder) -> Result<Self, TransportError> {
        ensure_crypto_provider();
        let client = builder
            .build()
            .map_err(|e| reqwest_transport_error(&e, HttpFailurePhase::Build))?;
        Ok(ReqwestTransport {
            client,
            loopback_http_for_tests: false,
            max_response_bytes: MAX_TRANSPORT_RESPONSE_BYTES,
        })
    }
}

#[cfg(all(test, feature = "http"))]
mod tls_tests;

/// Read at most `cap` bytes from `r`, refusing anything larger, and giving up at `deadline`.
///
/// **Deliberately free of `reqwest`** — it takes `impl Read`, so it compiles in the default build
/// and a test can drive it with a `Cursor`, a failing reader, or a dripping one. An earlier version
/// took a `reqwest::blocking::Response`, which meant it existed only under the `http` feature:
/// linted there, executed by no gate at all.
///
/// # Why this takes a deadline (PERF-2)
///
/// This function replaced `reqwest`'s own `text()`, and that swap **introduced a hang** that
/// `text()` did not have. Measured: a drip server was still being read **172 seconds past** a
/// 60-second client deadline, while the pre-change `text()` path errored at exactly 30.0s under
/// an identical drip.
///
/// **Which phase owns which bound — the precise version, because the loose one is dangerous.**
/// `reqwest`'s client timeout *is* a running total over the **response head**: connect, send,
/// status line and headers. Measured, a peer that sends a valid status line and then drips header
/// bytes forever is cut off at exactly the client deadline, by `reqwest`, with no help from here.
/// It degrades to **per read-wait** only over the **body**, and only once the body read is taken
/// out from under `reqwest`'s own bookkeeping — which is exactly what replacing `text()` with this
/// loop did.
///
/// So this is **not an inherited `reqwest` weakness**. The gap was created by moving the read
/// here, and it is re-created by any future change that takes a read into its own hands. That is
/// the thing to watch for, not `reqwest`. Saying "reqwest's timeout is per-wait" without the split
/// invites a reader to conclude this deadline is redundant *wherever* `reqwest` is involved and
/// delete it; over the body it is the only bound there is.
///
/// | peer behaviour              | phase         | outcome                          |
/// |-----------------------------|---------------|----------------------------------|
/// | headers done, body drips    | body read     | 60.0s — this function's deadline  |
/// | status line, headers drip   | response head | 60.0s — `reqwest`'s client timeout |
///
/// A **zero-byte** stall also cuts at the client deadline, which is why the hang was invisible:
/// every probe written for the original bound tested silence, and silence was the one shape that
/// already worked. "It fails rather than hanging" was true for the case that had been tried and
/// false in general.
///
/// So the loop owns its own deadline. It is checked before every read and after every chunk, which
/// bounds total elapsed time regardless of how the bytes are paced.
///
/// Reads `cap + 1` so **"exactly at the cap" is distinguishable from "over it"**: stopping at
/// exactly `cap` would silently truncate a legitimately cap-sized body, and a truncated JSON body
/// surfaces as a confusing parse error rather than the size problem it is.
///
/// Errors carry the cap or the deadline and **nothing from the body**: a response body is
/// attacker-influenced and, on at least one real provider, contains key material.
pub fn read_capped(
    r: impl std::io::Read,
    cap: usize,
    deadline: Option<std::time::Instant>,
) -> Result<Vec<u8>, TransportError> {
    use std::io::Read;
    let expired = |d: Option<std::time::Instant>| d.is_some_and(|d| std::time::Instant::now() >= d);
    // `saturating_add`: a caller may legitimately pass `usize::MAX` to mean "no size cap, bound
    // me by the deadline alone", and `+ 1` on that overflows and panics in a debug build. Found by
    // the PERF-2 drip test, which does exactly that.
    let mut limited = r.take((cap as u64).saturating_add(1));
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8 * 1024];
    loop {
        if expired(deadline) {
            return Err(TransportError(
                "timed out reading the response body".to_string(),
            ));
        }
        let n = limited
            .read(&mut chunk)
            .map_err(|e| TransportError(e.to_string()))?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        // Checked inside the loop, so an over-cap body is refused as soon as it crosses rather
        // than after the whole thing is resident.
        if buf.len() > cap {
            return Err(TransportError(format!(
                "response exceeded the {cap}-byte transport cap"
            )));
        }
        if expired(deadline) {
            return Err(TransportError(
                "timed out reading the response body".to_string(),
            ));
        }
    }
    Ok(buf)
}

/// Read a response body with a hard ceiling, instead of `text()`'s read-to-end.
#[cfg(feature = "http")]
fn read_bounded(
    resp: reqwest::blocking::Response,
    max_bytes: usize,
) -> Result<HttpResponse, TransportError> {
    let status = resp.status().as_u16();
    // The body read gets its own deadline because the client timeout does not bound it (PERF-2).
    // Worst case is therefore the head phase plus this budget rather than a single
    // REQUEST_TIMEOUT_SECS — stated plainly rather than hidden, since the alternative is a bound
    // that only holds for peers that stay silent.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(REQUEST_TIMEOUT_SECS);
    let buf = read_capped(resp, max_bytes, Some(deadline))?;
    // Bodies are untrusted bytes; decode lossily rather than failing on bad UTF-8, so a
    // mangled response becomes a parse error the caller can map, not a transport error
    // that would trigger the degraded-fallback path for the wrong reason.
    Ok(HttpResponse {
        status,
        body: String::from_utf8_lossy(&buf).into_owned(),
    })
}

#[cfg(feature = "http")]
impl HttpTransport for ReqwestTransport {
    fn post_json(
        &self,
        url: &str,
        body: &str,
        bearer: Option<&str>,
    ) -> Result<HttpResponse, TransportError> {
        self.require_request_url(url)?;
        let mut req = self
            .client
            .post(url)
            .header("content-type", "application/json")
            .body(body.to_string());
        if let Some(t) = bearer {
            req = req.bearer_auth(t);
        }
        let resp = req
            .send()
            .map_err(|e| reqwest_transport_error(&e, HttpFailurePhase::Send))?;
        read_bounded(resp, self.max_response_bytes)
    }

    fn get(&self, url: &str, bearer: Option<&str>) -> Result<HttpResponse, TransportError> {
        self.require_request_url(url)?;
        let mut req = self.client.get(url);
        if let Some(t) = bearer {
            req = req.bearer_auth(t);
        }
        let resp = req
            .send()
            .map_err(|e| reqwest_transport_error(&e, HttpFailurePhase::Send))?;
        read_bounded(resp, self.max_response_bytes)
    }
}

/// Stream at most `cap` bytes from `r` into `w`, refusing a body larger than `cap` and giving up
/// at `deadline` (checked before every read and after every chunk, for the reason
/// [`read_capped`] documents). Holds one 64 KiB chunk in memory, whatever the body size.
///
/// Free of `reqwest` so it compiles and is tested in the default build. Errors are fixed text.
pub fn copy_capped(
    r: impl std::io::Read,
    w: &mut dyn std::io::Write,
    cap: u64,
    deadline: Option<std::time::Instant>,
) -> Result<u64, TransportError> {
    use std::io::Read;
    let expired = |d: Option<std::time::Instant>| d.is_some_and(|d| std::time::Instant::now() >= d);
    let mut limited = r.take(cap.saturating_add(1));
    let mut chunk = vec![0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        if expired(deadline) {
            return Err(TransportError("timed out reading the download".to_string()));
        }
        let n = limited
            .read(&mut chunk)
            .map_err(|_| TransportError("the download was interrupted".to_string()))?;
        if n == 0 {
            return Ok(total);
        }
        total += n as u64;
        if total > cap {
            return Err(TransportError(format!(
                "download exceeded the {cap}-byte cap"
            )));
        }
        w.write_all(&chunk[..n])
            .map_err(|_| TransportError("the download could not be written".to_string()))?;
    }
}

#[cfg(feature = "http")]
impl ReqwestTransport {
    /// GET `url` and stream its body into `sink`, for large binary downloads (the signed updater,
    /// FR-155). Same posture as every other request on this client: HTTPS only, ring, the OS
    /// trust store, and **no redirect is followed** (a 3xx is refused like any other non-2xx).
    /// The body is never buffered whole: [`copy_capped`] holds one chunk. `budget` replaces the
    /// client's 60 s request timeout for this one request and bounds the body read as well.
    pub fn download_to(
        &self,
        url: &str,
        sink: &mut dyn std::io::Write,
        max_bytes: u64,
        budget: std::time::Duration,
    ) -> Result<u64, TransportError> {
        self.require_request_url(url)?;
        let resp = self
            .client
            .get(url)
            .timeout(budget)
            .send()
            .map_err(|e| reqwest_transport_error(&e, HttpFailurePhase::Send))?;
        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(TransportError(format!(
                "download refused: HTTP status {status}"
            )));
        }
        copy_capped(
            resp,
            sink,
            max_bytes,
            Some(std::time::Instant::now() + budget),
        )
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod copy_capped_tests {
    use super::*;

    #[test]
    fn copies_a_body_at_or_under_the_cap_and_refuses_one_byte_over() {
        let body = vec![7u8; 200_000];
        let mut out = Vec::new();
        assert_eq!(copy_capped(&body[..], &mut out, 200_000, None), Ok(200_000));
        assert_eq!(out, body);
        let mut out = Vec::new();
        let err = copy_capped(&body[..], &mut out, 199_999, None).unwrap_err();
        assert!(err.0.contains("cap"), "{err}");
        assert!(out.len() as u64 <= 199_999, "never writes past the cap");
    }

    #[test]
    fn an_expired_deadline_stops_before_reading() {
        let body = [1u8; 10];
        let mut out = Vec::new();
        let past = std::time::Instant::now() - std::time::Duration::from_secs(1);
        assert!(copy_capped(&body[..], &mut out, 10, Some(past)).is_err());
        assert!(out.is_empty());
    }

    #[test]
    fn a_failing_sink_is_an_error_not_a_short_success() {
        struct Broken;
        impl std::io::Write for Broken {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("disk full"))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let body = [1u8; 10];
        assert!(copy_capped(&body[..], &mut Broken, 10, None).is_err());
    }
}

#[cfg(all(test, feature = "http"))]
mod failure_classifier_tests {
    use super::*;

    const EMPTY_ROOTS: &str = "No CA certificates were loaded from the system";
    const HOSTILE: &str = "https://user:password@probe.invalid/?key=QUERY-CANARY Bearer TOKEN-CANARY TRANSCRIPT-CANARY subject=CERT-CANARY\r\n<img src=x>";

    #[test]
    fn typed_tls_errors_map_to_fixed_messages_without_rendering_diagnostics() {
        use std::io::{Error, ErrorKind};

        let rejected = Error::new(
            ErrorKind::InvalidData,
            rustls::Error::InvalidCertificate(rustls::CertificateError::UnknownIssuer),
        );
        let empty = Error::other(rustls::Error::General(EMPTY_ROOTS.into()));
        let unrelated = rustls::Error::General(format!("{EMPTY_ROOTS} {HOSTILE}"));
        let fake = Error::other(format!("invalid peer certificate: {HOSTILE}"));

        for (error, phase, expected) in [
            (
                &rejected as &dyn std::error::Error,
                HttpFailurePhase::Send,
                "cloud TLS certificate rejected",
            ),
            (
                &empty,
                HttpFailurePhase::Build,
                "cloud TLS trust store empty",
            ),
            (
                &unrelated,
                HttpFailurePhase::Build,
                "cloud HTTP client setup failed",
            ),
            (&fake, HttpFailurePhase::Send, "cloud transport unavailable"),
        ] {
            let reason = classify_http_failure(error, phase);
            assert_eq!(reason.canonical_message(), expected);
            assert_eq!(DegradedNoteReason::from_transport_message(expected), reason);
        }
        assert_eq!(
            DegradedNoteReason::from_transport_message(&format!(
                "cloud TLS certificate rejected {HOSTILE}"
            )),
            DegradedNoteReason::TransportUnavailable
        );
    }

    #[derive(Debug)]
    struct Link(Box<dyn std::error::Error>);

    impl std::fmt::Display for Link {
        fn fmt(&self, _: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            panic!("transport errors must not format the underlying cause")
        }
    }

    impl std::error::Error for Link {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(self.0.as_ref())
        }
    }

    #[test]
    fn typed_cause_inspection_stops_after_eight_nodes_including_root() {
        let tls =
            || Box::new(rustls::Error::General(EMPTY_ROOTS.into())) as Box<dyn std::error::Error>;
        let eighth = (0..7).fold(tls(), |inner, _| Box::new(Link(inner)));
        assert_eq!(
            classify_http_failure(eighth.as_ref(), HttpFailurePhase::Build),
            DegradedNoteReason::NoTrustedCertificates,
        );
        assert_eq!(
            classify_http_failure(&Link(eighth), HttpFailurePhase::Build),
            DegradedNoteReason::ClientSetupFailed,
        );
    }
}
