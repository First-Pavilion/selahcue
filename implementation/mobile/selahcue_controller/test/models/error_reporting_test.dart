/// Opt-in crash reporting: three gates (DSN, consent, release build) and a scrubber that
/// removes the pairing invite, LAN addresses, tokens and emails. The real Sentry client is
/// never started; a fake backend records start/stop.
library;

// `extra` is deprecated for new data; the scrubber must still clear it.
// ignore_for_file: deprecated_member_use

import 'dart:async';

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
  _moreTests();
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

class _GatedBackend implements ReportingBackend {
  final List<String> calls = [];
  final Completer<void> startGate = Completer<void>();
  @override
  Future<void> start(String dsn, String? release) async {
    calls.add('start-begin');
    await startGate.future;
    calls.add('start-end');
  }

  @override
  Future<void> stop() async => calls.add('stop');
}

void _moreTests() {
  group('opt-out race', () {
    test('turning reports off while the SDK is still starting ends stopped', () async {
      final b = _GatedBackend();
      final r = ErrorReporting(dsn: 'x', releaseBuild: true, backend: b);
      final on = r.apply(true);
      await Future<void>.delayed(Duration.zero); // let start begin: it is now in flight
      expect(b.calls, ['start-begin']);
      final off = r.apply(false); // the person changes their mind straight away
      b.startGate.complete();
      await Future.wait([on, off]);
      expect(r.running, isFalse);
      expect(b.calls.last, 'stop');
    });
  });

  group('wiring', () {
    test('bindConsent applies now and on every settings change', () async {
      final b = _FakeBackend();
      final r = _reporting(b);
      final s = SettingsController(store: _MemStore(), wakelock: _NoWakelock());
      await bindConsent(s, () => s.crashReports, r);
      expect(r.running, isFalse);
      // No explicit apply: the settings change alone must flip the client (proves the listener).
      await s.setCrashReports(true);
      await r.idle;
      expect(r.running, isTrue);
      await s.setCrashReports(false);
      await r.idle;
      expect(r.running, isFalse);
      expect(b.calls, ['start:https://k@o1.ingest.sentry.io/1', 'stop']);
    });

    test('canReport needs a DSN AND a release build', () {
      expect(ErrorReporting(dsn: '', releaseBuild: true, backend: _FakeBackend()).canReport, isFalse);
      expect(ErrorReporting(dsn: 'x', releaseBuild: false, backend: _FakeBackend()).canReport, isFalse);
      expect(ErrorReporting(dsn: 'x', releaseBuild: true, backend: _FakeBackend()).canReport, isTrue);
    });

    test('SDK options: errors only, native layer and sessions off, scrubbers installed', () {
      final o = SentryFlutterOptions();
      configureOptions(o, 'https://k@o1.ingest.sentry.io/1', 'r1');
      expect(o.sendDefaultPii, isFalse);
      expect(o.tracesSampleRate, isNull);
      expect(o.attachScreenshot, isFalse);
      expect(o.attachViewHierarchy, isFalse);
      expect(o.replay.sessionSampleRate, 0);
      expect(o.replay.onErrorSampleRate, 0);
      expect(o.enableAutoSessionTracking, isFalse);
      expect(o.enableNativeCrashHandling, isFalse);
      expect(o.anrEnabled, isFalse);
      expect(o.enableAppHangTracking, isFalse);
      expect(o.enableWatchdogTerminationTracking, isFalse);
      expect(o.enableAutoNativeBreadcrumbs, isFalse);
      expect(o.beforeSend, isNotNull);
      expect(o.beforeBreadcrumb, isNotNull);
    });
  });

  group('scrubber coverage', () {
    test('compressed IPv6, mDNS service names, basic auth and short pairing text', () {
      for (final raw in [
        'fe80::1',
        'fe80::a1b2:c3d4',
        '::1',
        'fd00::1234',
        '2001:db8::ff00:42:8329',
        'fe80::1c2b%en0',
        '2001:0db8:0000:0000:0000:ff00:0042:8329',
      ]) {
        final out = scrubText('connect to $raw failed');
        expect(out, 'connect to [ip] failed', reason: raw);
      }
      expect(scrubText('Grace Church Operator._selahcue._tcp.local lost'), '[service] lost');
      expect(scrubText('Authorization: Basic dXNlcjpwYXNz'), 'Authorization: Basic [Filtered]');
    });

    test('scrubbing a huge string with no match is fast', () {
      final big = 'x' * 200000;
      final sw = Stopwatch()..start();
      scrubText(big);
      scrubText('a. ' * 70000);
      scrubText('a-' * 4000); // hyphen-heavy run: the credential rule must stay linear
      scrubText('a-' * 100000);
      expect(sw.elapsedMilliseconds, lessThan(1500));
    });

    test('a secret straddling the cut is never left half-visible', () {
      final secrets = [
        'pastor@church.org',
        '192.168.1.20',
        'Grace Church Operator._selahcue._tcp.local',
        '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
      ];
      for (final secret in secrets) {
        // Put the output cut (8000 characters) 1..len-1 characters into the secret.
        for (var inside = 1; inside < secret.length; inside += 3) {
          final prefix = ('a ' * 4000).substring(0, 8000 - inside);
          final out = scrubText(prefix + secret + ' tail' * 100);
          final head = secret.substring(0, secret.length > 8 ? 8 : secret.length);
          expect(out.contains(head), isFalse, reason: '$secret cut $inside chars in');
        }
      }
    });

    test('Unicode and punctuated church names in a service name are fully redacted', () {
      expect(scrubText('lost Église Saint-Pierre._selahcue._tcp.local now'), contains('[service]'));
      expect(scrubText('Grace & Truth, Lagos._selahcue._tcp.local'), '[service]');
      expect(scrubText('Église Saint-Pierre._selahcue._tcp.local').contains('glise'), isFalse);
    });

    test('Basic credentials are redacted but the words Basic/Digest are not', () {
      expect(scrubText('Authorization: Basic dXNlcjpwYXNz'), 'Authorization: Basic [Filtered]');
      expect(scrubText('Digest authentication not supported'), 'Digest authentication not supported');
      expect(scrubText('Basic settings screen'), 'Basic settings screen');
    });

    test('a failed start is followed by a best-effort stop', () async {
      final b = _FailStartBackend();
      final r = ErrorReporting(dsn: 'x', releaseBuild: true, backend: b);
      await r.apply(true);
      expect(r.running, isFalse);
      expect(b.calls, ['start', 'stop']);
    });

    test('ordinary text survives: Dart paths, scoped names, times and long identifiers', () {
      expect(scrubText('Foo::bar threw'), 'Foo::bar threw');
      expect(scrubText('at 12:30:45 in package:selahcue/x.dart'), 'at 12:30:45 in package:selahcue/x.dart');
      expect(scrubText('TheVeryLongWidgetTypeNameThatHasNoDigitsAtAll'), 'TheVeryLongWidgetTypeNameThatHasNoDigitsAtAll');
    });

    test('contexts free text, tags and mechanism data are scrubbed', () {
      final event = SentryEvent(
        tags: {'host': '192.168.1.5'},
        exceptions: [
          SentryException(
            type: 'E',
            value: 'v',
            mechanism: Mechanism(type: 't', data: {'m': 'a@b.co'}),
          ),
        ],
      );
      event.contexts['flutter_error_details'] = {'information': 'to 10.0.0.9'};
      final out = scrubEvent(event);
      expect(out.contexts.containsKey('flutter_error_details'), isFalse);
      expect(out.tags!['host'], '[ip]');
      expect(out.exceptions!.first.mechanism!.data['m'], '[email]');
    });
  });
}

class _FailStartBackend implements ReportingBackend {
  final List<String> calls = [];
  @override
  Future<void> start(String dsn, String? release) async {
    calls.add('start');
    throw StateError('half built');
  }

  @override
  Future<void> stop() async => calls.add('stop');
}

class _ThrowingBackend implements ReportingBackend {
  @override
  Future<void> start(String dsn, String? release) async => throw StateError('boom');
  @override
  Future<void> stop() async {}
}
