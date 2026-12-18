/// Opt-in crash and error reporting for the mobile controller (Sentry).
///
/// Three independent gates, all of which must be open before anything leaves the phone:
///   1. [ErrorReporting.available] — a DSN was compiled in (`--dart-define=SENTRY_DSN=...`).
///      Without one the SDK is never started and the Config toggle is hidden.
///   2. The person turned "Send crash reports" ON in Config → PREFERENCES (default OFF,
///      matching the desktop app, ADR-0011). Turning it off closes the client at once.
///   3. A release build. Debug and profile builds never send, even with a DSN.
///
/// What is sent is errors and crashes only: no tracing, no Session Replay, no logs, no
/// screenshots, no view hierarchy, no user, no request. [scrubEvent] is the `beforeSend`
/// hook and does not trust the SDK options: the pairing invite (`selahcue://` URI with its
/// one-time token), the operator's LAN address, bearer tokens and emails are removed from
/// every string that remains. The phone talks only to the operator on the local network, so
/// an address or token in a message is the main thing that could leak.
///
/// The Sentry client is injected ([ReportingBackend]) so tests never start the real SDK.
library;

// `SentryEvent.extra` is deprecated for NEW data; it is cleared here because older code paths
// can still fill it. The injected-dependency constructor maps named params to private fields.
// ignore_for_file: deprecated_member_use, prefer_initializing_formals

import 'package:flutter/foundation.dart' show kReleaseMode;
import 'package:sentry_flutter/sentry_flutter.dart';

/// The build-time DSN. Empty means reporting does not exist in this build.
const String _compiledDsn = String.fromEnvironment('SENTRY_DSN');
const String _compiledRelease = String.fromEnvironment('SENTRY_RELEASE');

const String redacted = '[Filtered]';

final RegExp _inviteUri = RegExp(r'selahcue://\S+', caseSensitive: false);
final RegExp _bearer = RegExp(r'Bearer\s+[A-Za-z0-9._~+/=-]+', caseSensitive: false);
final RegExp _email = RegExp(r'[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}');
final RegExp _ipv4 = RegExp(r'(?<![\d.])(?:\d{1,3}\.){3}\d{1,3}(?![\d.])(?::\d{1,5})?');
final RegExp _ipv6 = RegExp(r'\b(?:[0-9a-fA-F]{1,4}:){2,7}[0-9a-fA-F]{1,4}\b');
final RegExp _mdnsHost = RegExp(r'\b[A-Za-z0-9-]+\.local\b', caseSensitive: false);
final RegExp _query = RegExp(r'(?<=\S)\?[^\s#"<>)\]]+');
// A long run of hex/base64url is a credential or fingerprint, not prose.
final RegExp _secretLike = RegExp(r'\b[A-Za-z0-9_-]{32,}\b');

/// Remove anything that could identify a person, a church network or a credential.
String scrubText(String text) => text
    .replaceAll(_inviteUri, redacted)
    .replaceAll(_bearer, 'Bearer $redacted')
    .replaceAll(_email, '[email]')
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
  event.breadcrumbs = event.breadcrumbs
      ?.map(
        (b) => Breadcrumb(
          message: b.message == null ? null : scrubText(b.message!),
          category: b.category,
          level: b.level,
          type: b.type,
          timestamp: b.timestamp,
        ),
      )
      .toList();
  final message = event.message;
  if (message != null) {
    event.message = SentryMessage(scrubText(message.formatted));
  }
  for (final e in event.exceptions ?? const <SentryException>[]) {
    final value = e.value;
    if (value != null) e.value = scrubText(value);
  }
  return event;
}

/// Starts and stops the real Sentry client. Abstracted so tests inject a fake.
abstract interface class ReportingBackend {
  Future<void> start(String dsn, String? release);
  Future<void> stop();
}

class SentryBackend implements ReportingBackend {
  const SentryBackend();

  @override
  Future<void> start(String dsn, String? release) => SentryFlutter.init((o) {
        o.dsn = dsn;
        o.release = release;
        o.environment = 'production';
        o.sendDefaultPii = false;
        // Errors and crashes only.
        o.tracesSampleRate = null;
        o.attachScreenshot = false;
        o.attachViewHierarchy = false;
        o.replay.sessionSampleRate = 0;
        o.replay.onErrorSampleRate = 0;
        o.enableUserInteractionBreadcrumbs = false;
        o.maxBreadcrumbs = 20;
        o.beforeSend = (event, hint) => scrubEvent(event);
        o.beforeBreadcrumb = (crumb, hint) => crumb == null
            ? null
            : Breadcrumb(
                message: crumb.message == null ? null : scrubText(crumb.message!),
                category: crumb.category,
                level: crumb.level,
                type: crumb.type,
                timestamp: crumb.timestamp,
              );
      });

  @override
  Future<void> stop() => Sentry.close();
}

class ErrorReporting {
  final String _dsn;
  final String? _release;
  final bool _releaseBuild;
  final ReportingBackend _backend;
  bool _running = false;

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

  /// True when this build can report at all (a DSN was compiled in).
  bool get available => _dsn.isNotEmpty;

  bool get running => _running;

  /// Reconcile the SDK with the person's choice. Best-effort: a failure here must never
  /// reach app startup or the Config sheet.
  Future<void> apply(bool consent) async {
    final shouldRun = consent && available && _releaseBuild;
    if (shouldRun == _running) return;
    try {
      if (shouldRun) {
        await _backend.start(_dsn, _release);
      } else {
        await _backend.stop();
      }
      _running = shouldRun;
    } catch (_) {
      // Reporting is a convenience; never break the controller over it.
    }
  }
}
