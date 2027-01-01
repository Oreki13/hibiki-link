import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:hibiki/wifi.dart';
import 'package:integration_test/integration_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:mobile_scanner/mobile_scanner.dart';

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  testWidgets('QR Rust, verifikasi dua arah, koneksi ulang dan pencabutan', (
    tester,
  ) async {
    final png = File('${Directory.systemTemp.path}/pair-test.png');
    await png.writeAsBytes(
      base64Decode(const String.fromEnvironment('TEST_QR')),
    );
    final scanner = MobileScannerController();
    final result = await scanner.analyzeImage(
      png.path,
      formats: const [BarcodeFormat.qrCode],
    );
    await png.delete();
    await scanner.dispose();
    final qr = result!.barcodes.single.rawValue!;
    var state = WifiState();
    wifi.setMethodCallHandler((call) async {
      state = WifiState(call.arguments);
    });
    addTearDown(() => wifi.setMethodCallHandler(null));
    Future<void> waitFor(String phase) async {
      for (var i = 0; i < 150; i++) {
        await tester.pump(const Duration(milliseconds: 100));
        if (state.phase == phase) return;
        if (state.error != null) fail(state.error!);
      }
      fail('Menunggu $phase, status terakhir ${state.phase}');
    }

    final modified = jsonDecode(qr) as Map<String, dynamic>;
    final pin = modified['pin'] as String;
    modified['pin'] = pin.substring(0, 63) + (pin.endsWith('0') ? '1' : '0');
    await wifi.invokeMethod('scan', jsonEncode(modified));
    for (var i = 0; i < 100 && state.error == null; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
    expect(state.error, contains('TLS'));
    expect(state.devices, isEmpty);
    state = WifiState();
    await wifi.invokeMethod('scan', qr);
    await waitFor('verify');
    expect(state.code, matches(RegExp(r'^[0-9]{6}$')));
    expect(state.devices, isEmpty);
    await wifi.invokeMethod('approve', state.request);
    await waitFor('connected');
    final desktop = state.devices.single;
    const relay = bool.fromEnvironment('RELAY_TEST');
    if (relay) {
      // The desktop closes its Wi-Fi port, as if the phone had left that network.
      for (var i = 0; i < 300 && !state.relay; i++) {
        await tester.pump(const Duration(milliseconds: 100));
      }
      expect(state.relay, isTrue);
    }
    const mirror = bool.fromEnvironment('MIRROR_TEST');
    const adb = bool.fromEnvironment('ADB_TEST');
    const audio = bool.fromEnvironment('AUDIO_TEST');
    const denied = bool.fromEnvironment('AUDIO_DENIED_TEST');
    if (mirror) {
      for (var i = 0; i < 250 && state.mirror == null; i++) {
        await tester.pump(const Duration(milliseconds: 100));
      }
      expect(state.mirror, isNotNull);
      if (adb) {
        expect(
          state.adbMirror,
          isTrue,
          reason: 'ADB fell back to MediaProjection',
        );
      } else {
        if (audio || denied) expect(state.audio, 'available');
        await wifi.invokeMethod(
          audio || denied ? 'shareScreenAudio' : 'shareScreen',
          state.mirror,
        );
      }
      for (var i = 0; i < 900 && !state.sharing && state.mirror != null; i++) {
        await Future<void>.delayed(const Duration(milliseconds: 100));
      }
      expect(state.sharing, isTrue);
      expect(
        state.audio,
        denied
            ? 'unavailable'
            : audio
            ? 'active'
            : null,
      );
      if (const bool.fromEnvironment('CONTROL_TEST')) {
        // Desktop taps (0.25, 0.75), swipes upward, then presses Back.
        final touches = <Offset>[];
        var moves = 0;
        binding.shouldPropagateDevicePointerEvents = true;
        await tester.pumpWidget(const MaterialApp(home: SizedBox()));
        final navigator = tester.state<NavigatorState>(find.byType(Navigator));
        navigator.push(
          MaterialPageRoute<void>(
            builder: (_) => Listener(
              behavior: HitTestBehavior.opaque,
              onPointerDown: (e) => touches.add(e.position),
              onPointerMove: (_) => moves++,
            ),
          ),
        );
        await tester.pumpAndSettle();
        for (
          var i = 0;
          i < 300 &&
              !(state.control == 'pending' &&
                  (state.nativeControl || state.remote));
          i++
        ) {
          await tester.pump(const Duration(milliseconds: 100));
        }
        expect(state.control, 'pending');
        expect(state.nativeControl, adb);
        if (!adb) expect(state.remote, isTrue);
        await wifi.invokeMethod('grantControl', state.mirror);
        for (var i = 0; i < 200 && navigator.canPop(); i++) {
          await tester.pump(const Duration(milliseconds: 100));
        }
        final size = tester.view.physicalSize / tester.view.devicePixelRatio;
        expect(state.control, 'active');
        expect(touches, hasLength(2));
        expect(touches.first.dx / size.width, closeTo(0.25, 0.05));
        expect(touches.first.dy / size.height, closeTo(0.75, 0.05));
        expect(moves, greaterThan(0));
        expect(
          navigator.canPop(),
          isFalse,
          reason: 'Back did not close the test route',
        );
        binding.shouldPropagateDevicePointerEvents = false;

        if (!state.remote) {
          await wifi.invokeMethod('revokeControl', state.mirror);
        } else {
          // The integration binding uses Android’s input connection.
          String? submitted;
          final text = TextEditingController();
          final password = TextEditingController();
          final secret = FocusNode();
          addTearDown(() {
            text.dispose();
            password.dispose();
            secret.dispose();
          });
          await tester.pumpWidget(
            MaterialApp(
              home: Scaffold(
                body: Column(
                  children: [
                    TextField(
                      controller: text,
                      autofocus: true,
                      maxLines: 3,
                      textInputAction: TextInputAction.send,
                      onSubmitted: (value) => submitted = value,
                      onEditingComplete: () {},
                    ),
                    TextField(
                      controller: password,
                      focusNode: secret,
                      obscureText: true,
                    ),
                  ],
                ),
              ),
            ),
          );
          const expected = 'Hai 😊\n日本語';
          for (var i = 0; i < 150 && submitted == null; i++) {
            await tester.pump(const Duration(milliseconds: 100));
          }
          expect(text.text, expected);
          expect(submitted, expected);
          secret.requestFocus();
          await tester.pumpAndSettle();
          expect(secret.hasFocus, isTrue);
          for (var i = 0; i < 60 && state.sharing; i++) {
            await tester.pump(const Duration(milliseconds: 100));
          }
          expect(password.text, isEmpty);
          expect(text.text, expected);
        }
        await tester.pumpWidget(const SizedBox.shrink());
        await tester.pumpAndSettle();
      }
      for (var i = 0; i < 500 && state.sharing; i++) {
        await tester.pump(const Duration(milliseconds: 100));
      }
      expect(state.sharing, isFalse);
      expect(state.audio, isNull);
      expect(state.connected, isTrue);
    }
    if (const bool.fromEnvironment('NOTIFY_TEST')) {
      for (var i = 0; i < 300 && !state.listening; i++) {
        await tester.pump(const Duration(milliseconds: 100));
      }
      expect(state.access, isTrue);
      expect(state.listening, isTrue);
      Future<void> share(bool content) => wifi.invokeMethod('configure', {
        'desktop': desktop.id,
        'packages': [
          'com.android.shell',
          if (!content) 'com.google.android.apps.messaging',
        ],
        'content': content,
      });
      await share(true);
      // The phone loses its network three times before the access is revoked. Once the PC has
      // seen the result of the first time, hide the content and add a chat app.
      for (var i = 0; i < 600 && state.connected; i++) {
        await tester.pump(const Duration(milliseconds: 100));
      }
      for (var i = 0; i < 300 && !state.connected; i++) {
        await tester.pump(const Duration(milliseconds: 100));
      }
      await tester.pump(const Duration(seconds: 2));
      await share(false);
      for (var i = 0; i < 900 && state.access; i++) {
        await tester.pump(const Duration(milliseconds: 100));
      }
      expect(state.access, isFalse);
      expect(state.connected, isTrue);
    }
    await tester.pump(const Duration(milliseconds: 500));
    await wifi.invokeMethod('disconnect');
    await waitFor('idle');
    await wifi.invokeMethod('connect', desktop.id);
    await waitFor('connected');
    if (mirror) {
      expect(state.quickMirror, isTrue);
      if (audio || denied) expect(state.mirrorAudio, audio && !denied);
    }
    await tester.pump(const Duration(milliseconds: 500));
    await wifi.invokeMethod('forget', desktop.id);
    await waitFor('idle');
    expect(state.devices, isEmpty);
    await wifi.invokeMethod('scan', qr);
    for (var i = 0; i < 100 && state.error == null; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
    // Pairing never goes through the relay.
    expect(
      state.error,
      contains(relay ? 'Desktop tidak terjangkau' : 'sudah digunakan'),
    );
  });
}
