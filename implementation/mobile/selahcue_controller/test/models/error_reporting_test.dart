/// Opt-in crash reporting: three gates (DSN, consent, release build) and a scrubber that
/// removes the pairing invite, LAN addresses, tokens and emails. The real Sentry client is
/// never started; a fake backend records start/stop.
library;

// `extra` is deprecated for new data; the scrubber must still clear it.
// ignore_for_file: deprecated_member_use

import 'package:flutter_test/flutter_test.dart';
import 'package:sentry_flutter/sentry_flutter.dart';
import 'package:selahcue_controller/models/error_reporting.dart';
import 'package:selahcue_controller/models/settings.dart';

class _FakeBackend implements ReportingBackend {
  final List<String> calls = [];
  @override
  Future<void> start(String dsn, String? release) async => calls.add('start:$dsn');
  @override
  Future<void> stop() async => calls.add('stop');
}

class _MemStore implements SettingsStore {
  String? value;
  @override
  Future<String?> read() async => value;
  @override
  Future<void> write(String v) async => value = v;
}

class _NoWakelock implements WakelockControl {
  @override
  Future<void> toggle(bool enabled) async {}
}

ErrorReporting _reporting(_FakeBackend b, {String dsn = 'https://k@o1.ingest.sentry.io/1', bool release = true}) =>
    ErrorReporting(dsn: dsn, releaseBuild: release, backend: b);

void main() {
  group('gates', () {
    test('nothing starts without consent', () async {
      final b = _FakeBackend();
      await _reporting(b).apply(false);
      expect(b.calls, isEmpty);
    });

    test('nothing starts without a compiled-in DSN, even with consent', () async {
      final b = _FakeBackend();
      final r = _reporting(b, dsn: '');
      expect(r.available, isFalse);
      await r.apply(true);
      expect(b.calls, isEmpty);
    });

    test('nothing starts in a non-release build, even with DSN and consent', () async {
      final b = _FakeBackend();
      await _reporting(b, release: false).apply(true);
      expect(b.calls, isEmpty);
    });

    test('consent + DSN + release starts once; turning it off stops it', () async {
      final b = _FakeBackend();
      final r = _reporting(b);
      await r.apply(true);
      await r.apply(true); // idempotent
      expect(r.running, isTrue);
      await r.apply(false);
      expect(r.running, isFalse);
      expect(b.calls, ['start:https://k@o1.ingest.sentry.io/1', 'stop']);
    });

    test('a backend failure never throws out of apply', () async {
      final r = ErrorReporting(dsn: 'x', releaseBuild: true, backend: _ThrowingBackend());
      await r.apply(true);
      expect(r.running, isFalse);
    });
  });

  group('settings', () {
    test('crash reports default OFF and persist a round-trip', () async {
      final store = _MemStore();
      final s = SettingsController(store: store, wakelock: _NoWakelock());
      await s.load();
      expect(s.crashReports, isFalse);
      await s.setCrashReports(true);
      final s2 = SettingsController(store: store, wakelock: _NoWakelock());
      await s2.load();
      expect(s2.crashReports, isTrue);
    });
  });

  group('scrubbing', () {
    test('text loses invite URIs, LAN addresses, tokens, emails and queries', () {
      const raw = 'pair selahcue://pair?host=192.168.1.20&token=abc failed for pastor@church.org '
          'at 10.0.0.5:8443 via church-mac.local with Bearer eyJhbGciOi.x.y '
          'key=0123456789abcdef0123456789abcdef0123 GET /x?secret=1';
      final out = scrubText(raw);
      for (final leaked in ['192.168', 'token=abc', 'pastor@', '10.0.0.5', 'church-mac', 'eyJhbG', '0123456789abcdef', 'secret=1']) {
        expect(out.contains(leaked), isFalse, reason: leaked);
      }
    });

    test('an event loses user, request, server name and extras; exception text is scrubbed', () {
      final event = SentryEvent(
        user: SentryUser(email: 'a@b.co'),
        request: SentryRequest(url: 'https://x/y?token=1'),
        serverName: 'church-mac',
        extra: {'host': '192.168.1.2'},
        message: SentryMessage('lost 192.168.1.2'),
        exceptions: [SentryException(type: 'StateError', value: 'bad a@b.co at 192.168.1.2')],
        breadcrumbs: [Breadcrumb(message: 'to 10.1.1.1', data: {'url': 'selahcue://x'})],
      );
      final out = scrubEvent(event);
      expect(out.user, isNull);
      expect(out.request, isNull);
      expect(out.serverName, isNull);
      expect(out.extra, isNull);
      final all = '${out.message?.formatted} ${out.exceptions!.first.value} ${out.breadcrumbs!.first.message}';
      expect(all.contains('192.168'), isFalse);
      expect(all.contains('a@b.co'), isFalse);
      expect(all.contains('10.1.1.1'), isFalse);
      expect(out.breadcrumbs!.first.data, isNull);
    });
  });
}

class _ThrowingBackend implements ReportingBackend {
  @override
  Future<void> start(String dsn, String? release) async => throw StateError('boom');
  @override
  Future<void> stop() async {}
}
