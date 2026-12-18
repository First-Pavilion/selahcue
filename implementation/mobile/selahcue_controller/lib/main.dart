/// SelahCue mobile controller: pair by QR with the operator host, then drive the
/// service (plan navigation, Go Live, blackout, timer) over the pinned-TLS link.
///
/// Structured MVC: `models/` (wire protocol, invite, session, stored profile) —
/// `controllers/` (pairing + live state, `ChangeNotifier`s, no widgets) —
/// `views/` (widgets only, bound via `ListenableBuilder`).
library;

import 'dart:async';

import 'package:flutter/material.dart';

import 'models/design_tokens.dart';
import 'models/error_reporting.dart';
import 'models/selah_theme.dart';
import 'models/session.dart';
import 'models/settings.dart';
import 'models/stored_session.dart';
import 'views/controller_view.dart';
import 'views/pairing_view.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  // Load persisted preferences (and apply keep-awake) before the first frame.
  final settings = SettingsController();
  await settings.load();
  // Crash reporting is opt-in and off unless this build has a DSN (models/error_reporting.dart).
  // Re-reconcile on every settings change so turning the toggle off stops the client at once.
  final reporting = ErrorReporting.instance;
  await reporting.apply(settings.crashReports);
  settings.addListener(() => reporting.apply(settings.crashReports));
  runApp(SelahCueApp(settings: settings));
}

class SelahCueApp extends StatelessWidget {
  final SettingsController settings;
  const SelahCueApp({super.key, required this.settings});

  @override
  Widget build(BuildContext context) {
    // SettingsScope sits ABOVE MaterialApp so the builder (reduce-motion), the
    // Config sheet, and action buttons (haptics) can all read it and rebuild.
    return SettingsScope(
      settings: settings,
      child: MaterialApp(
        title: 'SelahCue Controller',
        // No "DEBUG" ribbon over the live-control UI (it overlaps the top-bar).
        debugShowCheckedModeBanner: false,
        // Design 2.0. This is the ONLY place the theme is installed, and it is
        // what puts the `d2*` palette behind every ambient consumer the views
        // never colour by hand — Switch, dialogs, the text-field cursor and
        // selection, focus rings, snackbars, and any Scaffold that does not name
        // its own background. An inline `ThemeData` here (which is what shipped)
        // left `SelahTheme` dead code and every one of those surfaces on the
        // Design 1.0 blue/navy, invisibly to the widget suite.
        theme: SelahTheme.dark(),
        // Reduced motion (story 86ajp0b3d): the OS accessibility setting OR the
        // in-app preference (Config → PREFERENCES) disables page transitions.
        builder: (context, child) {
          final reduce =
              MediaQuery.of(context).disableAnimations ||
              SettingsScope.of(context).reduceMotion;
          if (reduce && child != null) {
            return Theme(
              data: Theme.of(context).copyWith(
                pageTransitionsTheme: PageTransitionsTheme(
                  builders: {
                    for (final platform in TargetPlatform.values)
                      platform: const _NoTransitionsBuilder(),
                  },
                ),
              ),
              child: child,
            );
          }
          return child ?? const SizedBox.shrink();
        },
        home: const Launcher(),
      ),
    );
  }
}

/// Route transitions render instantly under reduced motion.
class _NoTransitionsBuilder extends PageTransitionsBuilder {
  const _NoTransitionsBuilder();

  @override
  Widget buildTransitions<T>(
    PageRoute<T> route,
    BuildContext context,
    Animation<double> animation,
    Animation<double> secondaryAnimation,
    Widget child,
  ) => child;
}

/// Reconnect with stored credentials, or fall into pairing.
class Launcher extends StatefulWidget {
  /// How to open the authenticated session at launch. A test seam with the same
  /// shape as [LiveController]'s: it defaults to the production
  /// `SelahSession.connect`, and lets a test make the launch connect fail in a
  /// specific way without a real socket.
  final Future<ControllerSession> Function({
    required String host,
    required int port,
    required String pinHex,
    required Credentials creds,
  })?
  connect;

  const Launcher({super.key, this.connect});

  @override
  State<Launcher> createState() => _LauncherState();
}

class _LauncherState extends State<Launcher> {
  String? _status;

  @override
  void initState() {
    super.initState();
    _start();
  }

  Future<void> _start() async {
    // A brief brand moment, run in parallel with the reconnect attempt so the
    // splash never adds perceptible delay.
    final brand = Future<void>.delayed(const Duration(milliseconds: 900));
    StoredSession? loaded;
    try {
      loaded = await StoredSession.load();
    } on Object {
      // An unavailable keystore must not strand startup on the splash. Keep
      // the stored profile intact and use the existing first-run Connect path.
      loaded = null;
    }
    final stored = loaded;
    if (!mounted) return;
    if (stored == null) {
      // First run: no delay-then-pair; show the splash briefly, then Connect.
      await brand;
      if (mounted) _goPair();
      return;
    }
    setState(() => _status = 'Reconnecting to ${stored.host}…');
    // This guard covers only connect: a failure after it has succeeded (during the
    // brand delay or the navigation) must not be routed to Connect, which would
    // orphan the freshly-opened session.
    final ControllerSession session;
    try {
      final connect = widget.connect ?? SelahSession.connect;
      session = await connect(
        host: stored.host,
        port: stored.port,
        pinHex: stored.pinHex,
        creds: Credentials(deviceId: stored.deviceId, token: stored.token),
      );
    } on Object catch (e, stack) {
      // ANY connect failure goes straight to Connect (which explains the
      // situation), rather than stalling on the splash: credentials revoked, the
      // host moved, or the host answered the handshake with garbage (a
      // FormatException for non-JSON, a TypeError for a binary frame — neither
      // is a SessionException, and an unhandled one here left the splash
      // spinning for ever, 17tnw2b0vtj).
      //
      // An expected SessionException is routine. Anything else is a failure
      // nobody modelled, which this catch-all would hide, so its type and stack
      // are recorded (never its message: see the helper).
      if (e is! SessionException) debugReportUnexpectedConnectFailure(e, stack);
      await brand;
      if (mounted) _goPair();
      return;
    }
    await brand;
    if (!mounted) {
      // Unmounted during the brand delay — nothing will navigate to the
      // controller, so close the freshly-opened session rather than leak
      // its pinned-TLS socket (no-leak rule).
      unawaited(session.close());
      return;
    }
    Navigator.of(context).pushReplacement(
      MaterialPageRoute(
        builder: (_) => ControllerView(session: session, stored: stored),
      ),
    );
  }

  void _goPair() {
    Navigator.of(
      context,
    ).pushReplacement(MaterialPageRoute(builder: (_) => const PairingView()));
  }

  @override
  Widget build(BuildContext context) => SplashView(status: _status);
}

/// The branded splash (design handoff §2B): logo mark + wordmark + "CONTROLLER"
/// overline + a slim spinner, on `d2Base`. Stateless so it renders identically
/// during launch/reconnect and is directly widget-testable.
///
/// The overline uses `d2TextSecondary`, not `d2TextMuted`: muted measures under
/// 4.5:1 on `d2Base` (`design_tokens_test.dart`) and this is text.
///
/// The native cold-start splash is a GENERATED asset — `pubspec.yaml`'s
/// `flutter_native_splash.color` is its source of truth and now names the same
/// `d2Base` hex, but the emitted bitmaps are only rewritten by
/// `dart run flutter_native_splash:create`, which is a build step, not a code
/// change. Until that is run the cold-start colour is the Design 1.0 base —
/// 3/255 per channel away from this one.
class SplashView extends StatelessWidget {
  final String? status;
  const SplashView({super.key, this.status});

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      backgroundColor: DesignTokens.d2Base,
      body: Center(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            // The SelahCue brand mark — replaces the old "S" placeholder.
            // Decorative: the brand name is carried by the wordmark text below.
            Image.asset(
              'assets/selahcue-logo.png',
              width: 104,
              height: 104,
              semanticLabel: '',
            ),
            const SizedBox(height: 14),
            const Text(
              'SelahCue',
              style: TextStyle(
                fontSize: 26,
                fontWeight: FontWeight.w700,
                color: DesignTokens.d2Text,
              ),
            ),
            const Text(
              'CONTROLLER',
              style: TextStyle(
                fontSize: 12,
                fontWeight: FontWeight.w600,
                letterSpacing: 3,
                color: DesignTokens.d2TextSecondary,
              ),
            ),
            const SizedBox(height: 28),
            const SizedBox(
              width: 22,
              height: 22,
              child: CircularProgressIndicator(strokeWidth: 2),
            ),
            if (status != null) ...[
              const SizedBox(height: 16),
              Text(
                status!,
                textAlign: TextAlign.center,
                style: const TextStyle(
                  fontSize: 13,
                  color: DesignTokens.d2TextSecondary,
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }
}
