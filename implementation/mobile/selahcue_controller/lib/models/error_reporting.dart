/// Opt-in error reporting for the mobile controller (Sentry).
///
/// Three independent gates, all of which must be open before anything leaves the phone:
///   1. [ErrorReporting.available] — a DSN was compiled in (`--dart-define=SENTRY_DSN=...`).
///      Without one the SDK is never started and the Config toggle is hidden.
///   2. The person turned "Send error reports" ON in Config → PREFERENCES (default OFF,
///      matching the desktop app, ADR-0011). Turning it off closes the client at once.
///   3. A release build. Debug and profile builds never send, even with a DSN.
///
/// What is sent is Dart-side errors only: no tracing, no Session Replay, no screenshots, no
/// view hierarchy, no user, no request, no sessions. The Sentry NATIVE layer (iOS/Android
/// crash handlers, ANR, app-hang and watchdog reports, native breadcrumbs, release-health
/// sessions) is switched off in [configureOptions] because it builds events that bypass
/// [scrubEvent] (and on Android stamps a per-install user id), so an OS-level native crash is
/// NOT reported in this version. [scrubEvent] is the `beforeSend` hook: the pairing invite
/// (`selahcue://` URI with its one-time token), the operator's LAN address, mDNS service
/// names (which carry the church name), bearer/basic credentials and emails are removed from
/// every string that remains.
///
/// The Sentry client is injected ([ReportingBackend]) so tests never start the real SDK.
library;

// `SentryEvent.extra` is deprecated for NEW data; it is cleared here because older code paths
// can still fill it. The injected-dependency constructor maps named params to private fields.
// ignore_for_file: deprecated_member_use, prefer_initializing_formals

import 'package:flutter/foundation.dart' show ChangeNotifier, kReleaseMode;
import 'package:sentry_flutter/sentry_flutter.dart';

/// The build-time DSN. Empty means reporting does not exist in this build.
const String _compiledDsn = String.fromEnvironment('SENTRY_DSN');
const String _compiledRelease = String.fromEnvironment('SENTRY_RELEASE');

const String redacted = '[Filtered]';

final RegExp _inviteUri = RegExp(r'selahcue://\S+', caseSensitive: false);
final RegExp _bearer = RegExp(r'Bearer\s+[A-Za-z0-9._~+/=-]+', caseSensitive: false);
// Basic credentials are base64. Redact them after an Authorization header (any token), or when
// the token itself looks like base64 (a digit, `+`, `/` or `=`), so the prose "Basic settings"
// survives.
final RegExp _basicHeader = RegExp(r'(authorization\s*[:=]\s*"?)Basic\s+\S+', caseSensitive: false);
final RegExp _basic = RegExp(r'Basic\s+(?=[A-Za-z0-9+/]*[\d+/=])[A-Za-z0-9+/]{6,}={0,2}');
final RegExp _email = RegExp(r'[A-Za-z0-9._%+-]{1,64}@[A-Za-z0-9-]{1,63}(?:\.[A-Za-z0-9-]{1,63}){0,8}\.[A-Za-z]{2,24}');
final RegExp _ipv4 = RegExp(r'(?<![\d.])(?:\d{1,3}\.){3}\d{1,3}(?![\d.])(?::\d{1,5})?');
// IPv6 has either a `::` (any compressed form: `::1`, `fe80::1`, `2001:db8::ff00:42:8329`, with
// an optional `%en0` zone) or all eight groups.
final RegExp _ipv6 = RegExp(
  r'(?<![\w:])(?:(?:[0-9a-f]{1,4}(?::[0-9a-f]{1,4}){0,6})?::(?:[0-9a-f]{1,4}(?::[0-9a-f]{1,4}){0,6})?'
  r'|(?:[0-9a-f]{1,4}:){7}[0-9a-f]{1,4})(?:%\w+)?(?![\w:])',
  caseSensitive: false,
);
// `Grace Church Operator._selahcue._tcp.local`: the instance name is the church's name. DNS-SD
// instance names are any UTF-8 text up to 63 bytes (accents, `&`, commas), so take up to 63 of any
// character on the line before the service type; a bounded run keeps this linear.
final RegExp _mdnsService = RegExp(
  r'[^\n]{1,63}\._[a-z0-9-]+\._(?:tcp|udp)\.local',
  caseSensitive: false,
);
// A DNS label is at most 63 characters; unbounded, this is quadratic on a long `a-a-a-` run.
final RegExp _mdnsHost = RegExp(r'\b[A-Za-z0-9-]{1,63}\.local\b', caseSensitive: false);
final RegExp _query = RegExp(r'(?<=\S)\?[^\s#"<>)\]]+');
// A long run of letters/digits/_- that contains a digit is a credential or fingerprint, not a
// class name (a long identifier with no digit, such as a widget type, is kept).
// The lookahead is bounded: unbounded, it rescans the whole run at every `-` boundary.
final RegExp _secretLike = RegExp(r'\b(?=[A-Za-z_-]{0,200}\d)[A-Za-z0-9_-]{32,}\b');

/// `beforeSend` runs on the UI isolate, so a diagnostics dump of hundreds of KB must not stall the
/// controller. Scrub at most [_scrubWindow] characters, THEN cut the scrubbed output to
/// [_maxOutputLength]: cutting the raw text first could split a secret across the cut and leave its
/// first half. Because the output cap is far inside the window, nothing near the window edge (where
/// a secret is only partly recognisable) is ever kept.
const int _scrubWindow = 40000;
const int _maxOutputLength = 8000;

/// Remove anything that could identify a person, a church network or a credential.
String scrubText(String input) {
  final out = _scrub(input.length > _scrubWindow ? input.substring(0, _scrubWindow) : input);
  return out.length > _maxOutputLength || input.length > _scrubWindow
      ? '${out.substring(0, out.length < _maxOutputLength ? out.length : _maxOutputLength)}…'
      : out;
}

String _scrub(String text) => text
    .replaceAll(_inviteUri, redacted)
    .replaceAll(_bearer, 'Bearer $redacted')
    .replaceAllMapped(_basicHeader, (m) => '${m[1]}Basic $redacted')
    .replaceAll(_basic, 'Basic $redacted')
    .replaceAll(_email, '[email]')
    .replaceAll(_mdnsService, '[service]')
    .replaceAll(_ipv4, '[ip]')
    .replaceAll(_ipv6, '[ip]')
    .replaceAll(_mdnsHost, '[host]')
    .replaceAll(_query, '')
    .replaceAll(_secretLike, redacted);

/// `beforeSend`: returns the event with identifying data removed. Never drops the event.
SentryEvent scrubEvent(SentryEvent event) {
  event.user = null;
  event.request = null;
  event.serverName = null;
  event.extra = null;
  // The Flutter framework's free-text `context`/`information` land here; nothing else in
  // contexts is free text we control.
  event.contexts.remove('flutter_error_details');
  event.tags = event.tags?.map((k, v) => MapEntry(k, scrubText(v)));
  event.breadcrumbs = event.breadcrumbs?.map(_scrubCrumb).toList();
  final message = event.message;
  if (message != null) {
    event.message = SentryMessage(scrubText(message.formatted));
  }
  for (final e in event.exceptions ?? const <SentryException>[]) {
    final value = e.value;
    if (value != null) e.value = scrubText(value);
    final mechanism = e.mechanism;
    if (mechanism != null && mechanism.data.isNotEmpty) {
      mechanism.data = mechanism.data.map((k, v) => MapEntry(k, v is String ? scrubText(v) : v));
    }
  }
  return event;
}

Breadcrumb _scrubCrumb(Breadcrumb b) => Breadcrumb(
      message: b.message == null ? null : scrubText(b.message!),
      category: b.category,
      level: b.level,
      type: b.type,
      timestamp: b.timestamp,
    );

/// Every SDK option, in one place so a test can assert them without starting the SDK.
void configureOptions(SentryFlutterOptions o, String dsn, String? release) {
  o.dsn = dsn;
  o.release = release;
  o.environment = 'production';
  o.sendDefaultPii = false;
  // Errors only.
  o.tracesSampleRate = null;
  o.attachScreenshot = false;
  o.attachViewHierarchy = false;
  o.reportViewHierarchyIdentifiers = false;
  o.replay.sessionSampleRate = 0;
  o.replay.onErrorSampleRate = 0;
  o.enableUserInteractionBreadcrumbs = false;
  o.enableUserInteractionTracing = false;
  o.enableFramesTracking = false;
  o.maxBreadcrumbs = 20;
  // The native layer builds events that never pass through `beforeSend`, and sends a
  // release-health session on every foreground: switch all of it off.
  o.enableAutoSessionTracking = false;
  o.enableNativeCrashHandling = false;
  o.anrEnabled = false;
  o.enableAppHangTracking = false;
  o.enableWatchdogTerminationTracking = false;
  o.enableAutoNativeBreadcrumbs = false;
  o.enableNdkScopeSync = false;
  o.beforeSend = (event, hint) => scrubEvent(event);
  o.beforeBreadcrumb = (crumb, hint) => crumb == null ? null : _scrubCrumb(crumb);
}

/// Starts and stops the real Sentry client. Abstracted so tests inject a fake.
abstract interface class ReportingBackend {
  Future<void> start(String dsn, String? release);
  Future<void> stop();
}

class SentryBackend implements ReportingBackend {
  const SentryBackend();

  @override
  Future<void> start(String dsn, String? release) =>
      SentryFlutter.init((o) => configureOptions(o, dsn, release));

  @override
  Future<void> stop() => Sentry.close();
}

class ErrorReporting {
  final String _dsn;
  final String? _release;
  final bool _releaseBuild;
  final ReportingBackend _backend;
  bool _running = false;
  bool _consent = false;
  Future<void> _queue = Future<void>.value();

  ErrorReporting({
    String dsn = _compiledDsn,
    String release = _compiledRelease,
    bool releaseBuild = kReleaseMode,
    ReportingBackend backend = const SentryBackend(),
  })  : _dsn = dsn,
        _release = release.isEmpty ? null : release,
        _releaseBuild = releaseBuild,
        _backend = backend;

  /// Process-wide instance used by the app; tests build their own.
  static final ErrorReporting instance = ErrorReporting();

  /// True when this build has a DSN compiled in.
  bool get available => _dsn.isNotEmpty;

  /// True when reporting can actually happen in this build: a DSN AND a release build. The
  /// Config toggle is shown only then, so it never appears where it would do nothing.
  bool get canReport => available && _releaseBuild;

  bool get running => _running;

  /// Completes when every `apply` so far has finished (for tests and orderly shutdown).
  Future<void> get idle => _queue;

  /// Reconcile the SDK with the person's latest choice. Calls are serialised and each one
  /// re-reads the LATEST consent after any earlier start/stop finishes, so turning reports
  /// off while the SDK is still starting always ends with it stopped. Best-effort: a failure
  /// here must never reach app startup or the Config sheet.
  Future<void> apply(bool consent) {
    _consent = consent;
    return _queue = _queue.then((_) => _reconcile());
  }

  Future<void> _reconcile() async {
    final shouldRun = _consent && canReport;
    if (shouldRun == _running) return;
    try {
      if (shouldRun) {
        await _backend.start(_dsn, _release);
      } else {
        await _backend.stop();
      }
      _running = shouldRun;
    } catch (_) {
      // Reporting is a convenience; never break the controller over it. A start that failed
      // part-way may have left a half-built client: close it best-effort.
      if (shouldRun) {
        try {
          await _backend.stop();
        } catch (_) {}
      }
    }
  }
}

/// Apply [reporting] once now and again on every change of [source] (the settings controller).
/// Kept as a function so the app wiring is testable without `main()`.
Future<void> bindConsent(
  ChangeNotifier source,
  bool Function() consent,
  ErrorReporting reporting,
) {
  source.addListener(() => reporting.apply(consent()));
  return reporting.apply(consent());
}
