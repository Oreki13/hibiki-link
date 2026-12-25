import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:hibiki/main.dart';
import 'package:hibiki/wifi.dart';
import 'package:material_ui/material_ui.dart';

void main() {
  const pc = {
    'id': '000000001234abcd',
    'name': 'PC rumah',
    'ip': '192.168.1.8',
  };
  final calls = <MethodCall>[];
  final messenger =
      TestWidgetsFlutterBinding.ensureInitialized().defaultBinaryMessenger;
  setUp(() {
    calls.clear();
    messenger.setMockMethodCallHandler(wifi, (call) async {
      calls.add(call);
      if (call.method == 'apps') {
        return [
          {'package': 'test.chat', 'name': 'Pesan uji'},
        ];
      }
      return null;
    });
  });
  tearDown(() => messenger.setMockMethodCallHandler(wifi, null));

  Future<void> update(
    WidgetTester t,
    String phase, {
    String? mirror,
    bool? quickMirror,
    bool? mirrorAudio = true,
    bool sharing = false,
    String? control,
    String? audio,
    bool remote = false,
    bool nativeControl = false,
    bool access = false,
    bool listening = false,
  }) async {
    await messenger.handlePlatformMessage(
      wifi.name,
      wifi.codec.encodeMethodCall(
        MethodCall('state', {
          'phase': phase,
          'mirror': mirror,
          'quickMirror': quickMirror,
          'mirrorAudio': mirrorAudio,
          'sharing': sharing,
          'control': control,
          'audio': audio,
          'remote': remote,
          'nativeControl': nativeControl,
          'access': access,
          'listening': listening,
          'peer': pc,
          'code': '012345',
          'request': 'example-id',
          'devices': [if (phase == 'connected') pc],
        }),
      ),
      (_) {},
    );
    await t.pumpAndSettle();
  }

  testWidgets('ADB tetap meminta persetujuan tanpa Aksesibilitas', (t) async {
    await t.pumpWidget(const HibikiApp());
    await update(
      t,
      'connected',
      mirror: 'adb',
      sharing: true,
      control: 'pending',
      nativeControl: true,
    );
    expect(find.textContaining('lewat ADB'), findsOneWidget);
    expect(find.text('Buka Aksesibilitas'), findsNothing);
    expect(calls.any((c) => c.method == 'grantControl'), isFalse);
    await t.tap(find.text('Izinkan kendali'));
    expect(calls.last.method, 'grantControl');
    expect(calls.last.arguments, 'adb');
    await update(
      t,
      'connected',
      mirror: 'adb',
      sharing: true,
      control: 'pending',
    );
    expect(find.text('Buka Aksesibilitas'), findsOneWidget);
    expect(find.text('Izinkan kendali'), findsNothing);
  });

  testWidgets(
    'Kendali tanpa ADB perlu Aksesibilitas dan persetujuan terpisah',
    (t) async {
      await t.pumpWidget(const HibikiApp());
      await update(
        t,
        'connected',
        mirror: 'r3',
        sharing: true,
        control: 'pending',
      );
      expect(find.text('PC rumah meminta kendali HP'), findsOneWidget);
      expect(find.text('Izinkan kendali'), findsNothing);
      await t.tap(find.text('Buka Aksesibilitas'));
      expect(calls.last.method, 'accessibility');
      await update(
        t,
        'connected',
        mirror: 'r3',
        sharing: true,
        control: 'pending',
        remote: true,
      );
      expect(find.textContaining('mengetik di kolom aktif'), findsOneWidget);
      await t.tap(find.text('Izinkan kendali'));
      expect(calls.last.method, 'grantControl');
      expect(calls.last.arguments, 'r3');
      await update(
        t,
        'connected',
        mirror: 'r3',
        sharing: true,
        control: 'active',
        remote: true,
      );
      await t.tap(find.text('Cabut kendali'));
      expect(calls.last.method, 'revokeControl');
      expect(calls.last.arguments, 'r3');
      expect(find.text('Hentikan mirror'), findsOneWidget);
      await update(t, 'connected', mirror: 'r3', sharing: true, remote: true);
      expect(find.text('Layar sedang dibagikan'), findsOneWidget);
      expect(find.text('Cabut kendali'), findsNothing);
    },
  );

  testWidgets('Pengguna bisa mengubah pilihan audio sebelum berbagi', (
    t,
  ) async {
    await t.pumpWidget(const HibikiApp());
    await update(
      t,
      'connected',
      mirror: 'a',
      audio: 'available',
      mirrorAudio: false,
    );
    expect(find.textContaining('Media HP akan dibisukan'), findsOneWidget);
    await t.tap(find.text('Sertakan audio HP'));
    await t.pumpAndSettle();
    await t.tap(find.text('Bagikan layar'));
    expect(calls.last.method, 'shareScreenAudio');
    expect(calls.last.arguments, 'a');
    await update(
      t,
      'connected',
      mirror: 'a',
      sharing: true,
      audio: 'unavailable',
    );
    expect(find.textContaining('Audio tidak tersedia'), findsOneWidget);
    await update(t, 'connected', mirror: 'b', audio: 'available');
    await t.tap(find.text('Sertakan audio HP'));
    await t.pumpAndSettle();
    await t.tap(find.text('Bagikan layar'));
    expect(calls.last.method, 'shareScreen');
    await update(t, 'connected', mirror: 'c');
    expect(find.text('Sertakan audio HP'), findsNothing);
  });

  testWidgets('Mirror berikutnya meminta izin sekali dengan pilihan audio PC', (
    t,
  ) async {
    t.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await t.pumpWidget(const HibikiApp());
    await update(
      t,
      'connected',
      mirror: 'a',
      quickMirror: true,
      audio: 'available',
    );
    expect(find.text('Bagikan layar'), findsNothing);
    expect(find.textContaining('audio media ke PC rumah'), findsOneWidget);
    await update(t, 'connected', mirror: 'a', quickMirror: true);
    await update(t, 'connected', mirror: 'a', quickMirror: true, sharing: true);
    await update(t, 'connected', mirror: 'b', quickMirror: true);
    await update(
      t,
      'connected',
      mirror: 'c',
      quickMirror: true,
      audio: 'available',
      mirrorAudio: false,
    );
    expect(
      calls.where((c) => c.method == 'shareScreen').map((c) => c.arguments),
      ['b', 'c'],
    );
    expect(
      calls
          .where((c) => c.method == 'shareScreenAudio')
          .map((c) => c.arguments),
      ['a'],
    );
    expect(calls.any((c) => c.method == 'grantControl'), isFalse);
  });

  testWidgets(
    'Tunggu aplikasi dibuka dan abaikan permintaan yang sudah berakhir',
    (t) async {
      await t.pumpWidget(const HibikiApp());
      t.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
      await update(
        t,
        'connected',
        mirror: 'a',
        quickMirror: true,
        audio: 'available',
      );
      await update(t, 'connected', quickMirror: true);
      await update(
        t,
        'connected',
        mirror: 'b',
        quickMirror: true,
        audio: 'available',
      );
      expect(calls.any((c) => c.method.startsWith('shareScreen')), isFalse);
      t.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await t.pumpAndSettle();
      t.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
      t.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await t.pumpAndSettle();
      expect(
        calls
            .where((c) => c.method == 'shareScreenAudio')
            .map((c) => c.arguments),
        ['b'],
      );
    },
  );

  testWidgets('Pilihan audio dan pintasan dapat diubah terpisah per PC', (
    t,
  ) async {
    await t.pumpWidget(const HibikiApp());
    await update(t, 'connected', quickMirror: true);
    await t.tap(find.text('Pengaturan'));
    await t.pumpAndSettle();
    await t.ensureVisible(find.text('Sertakan audio HP'));
    await t.tap(find.text('Sertakan audio HP'));
    expect(calls.last.method, 'toggleMirrorAudio');
    expect(calls.last.arguments, pc['id']);
    await update(t, 'connected', quickMirror: true, mirrorAudio: false);
    await t.ensureVisible(find.text('Langsung buka izin Android'));
    await t.tap(find.text('Langsung buka izin Android'));
    expect(calls.last.method, 'toggleQuickMirror');
    expect(calls.last.arguments, pc['id']);
    await update(
      t,
      'connected',
      mirror: 'a',
      quickMirror: false,
      mirrorAudio: false,
      audio: 'available',
    );
    expect(calls.any((c) => c.method.startsWith('shareScreen')), isFalse);
    await t.tap(find.text('Sertakan audio HP'));
    await t.pumpAndSettle();
    await t.tap(find.text('Bagikan layar'));
    expect(calls.last.method, 'shareScreenAudio');
  });

  testWidgets('Permintaan mirror perlu persetujuan dan dapat dihentikan', (
    t,
  ) async {
    await t.pumpWidget(const HibikiApp());
    await update(t, 'connected', mirror: 'r1');
    expect(find.text('Bagikan layar ke PC rumah?'), findsOneWidget);
    expect(calls.any((c) => c.method == 'shareScreen'), isFalse);
    await t.tap(find.text('Tolak'));
    expect(calls.last.method, 'stopMirror');
    expect(calls.last.arguments, 'r1');
    await update(t, 'connected', mirror: 'r2');
    await t.tap(find.text('Bagikan layar'));
    expect(calls.last.method, 'shareScreen');
    expect(calls.last.arguments, 'r2');
    await update(t, 'connected', mirror: 'r2', sharing: true);
    await t.tap(find.text('Hentikan mirror'));
    expect(calls.last.method, 'stopMirror');
    await update(t, 'idle');
    expect(find.text('Hentikan mirror'), findsNothing);
  });

  testWidgets(
    'Izin terpisah dari koneksi dan isi dinonaktifkan secara default',
    (t) async {
      await t.pumpWidget(const HibikiApp());
      await update(t, 'connected');
      expect(find.text('Terhubung'), findsOneWidget);
      expect(find.text('Perlu izin'), findsOneWidget);
      await t.ensureVisible(find.text('Buka akses notifikasi'));
      await t.tap(find.text('Buka akses notifikasi'));
      expect(calls.last.method, 'access');
      await t.ensureVisible(find.text('Pilih aplikasi'));
      await t.tap(find.text('Pilih aplikasi'));
      await t.pumpAndSettle();
      await t.tap(find.text('Pesan uji'));
      await t.pumpAndSettle();
      await t.tap(find.text('Simpan (1)'));
      await t.pumpAndSettle();
      expect(calls.last.method, 'configure');
      expect(calls.last.arguments, {
        'desktop': pc['id'],
        'packages': ['test.chat'],
        'content': false,
      });
    },
  );

  testWidgets('Izin yang sudah ada tidak diminta lagi saat layanan terputus', (
    t,
  ) async {
    await t.pumpWidget(const HibikiApp());
    await update(t, 'idle', access: true);
    expect(find.text('Perlu izin'), findsNothing);
    expect(find.text('Menyambungkan'), findsOneWidget);
    expect(find.text('Buka akses notifikasi'), findsOneWidget);
    await t.tap(find.text('Pengaturan'));
    await t.pumpAndSettle();
    expect(find.text('Diizinkan'), findsOneWidget);
    await t.tap(find.text('Status'));
    await update(t, 'idle', access: true, listening: true);
    expect(find.text('Aktif'), findsOneWidget);
    expect(find.text('Menyambungkan'), findsNothing);
    expect(find.text('Buka akses notifikasi'), findsNothing);
  });

  testWidgets('Status diperiksa lagi saat aplikasi dibuka kembali', (t) async {
    await t.pumpWidget(const HibikiApp());
    await t.pumpAndSettle();
    calls.clear();
    for (final state in [
      AppLifecycleState.inactive,
      AppLifecycleState.hidden,
      AppLifecycleState.paused,
      AppLifecycleState.hidden,
      AppLifecycleState.inactive,
      AppLifecycleState.resumed,
    ]) {
      t.binding.handleAppLifecycleStateChanged(state);
    }
    expect(calls.map((c) => c.method), ['resume']);
  });

  testWidgets('Persetujuan lokal menunggu sesi nyata dari desktop', (t) async {
    await t.pumpWidget(const HibikiApp());
    await t.pumpAndSettle();
    expect(find.text('Terputus'), findsOneWidget);
    await t.tap(find.byTooltip('Pindai QR pairing'));
    await t.pumpAndSettle();
    expect(find.text('Buka kamera'), findsOneWidget);
    await update(t, 'verify');
    expect(find.text('012345'), findsOneWidget);
    await t.tap(find.text('Kode cocok'));
    expect(calls.last.method, 'approve');
    expect(calls.last.arguments, 'example-id');
    await update(t, 'waiting');
    expect(find.text('Terhubung'), findsNothing);
    await update(t, 'connected');
    expect(find.text('Terhubung'), findsOneWidget);
    await t.tap(find.text('Putuskan'));
    expect(calls.last.method, 'disconnect');
  });

  testWidgets('Menutup verifikasi membatalkan transaksi', (t) async {
    await t.pumpWidget(const HibikiApp());
    await t.pumpAndSettle();
    await t.tap(find.byTooltip('Pindai QR pairing'));
    await update(t, 'verify');
    await t.tap(find.text('Status'));
    expect(calls.last.method, 'disconnect');
    expect(calls.any((c) => c.method == 'approve'), isFalse);
  });

  testWidgets('Lupakan desktop memerlukan konfirmasi', (t) async {
    await t.pumpWidget(const HibikiApp());
    await update(t, 'connected');
    await t.tap(find.text('Pengaturan'));
    await t.pumpAndSettle();
    expect(find.text('Identitas Perangkat'), findsOneWidget);
    await t.ensureVisible(find.text('Lupakan'));
    await t.pumpAndSettle();
    await t.tap(find.text('Lupakan'));
    await t.pumpAndSettle();
    await t.tap(find.text('Batal'));
    await t.pumpAndSettle();
    expect(calls.any((c) => c.method == 'forget'), isFalse);
    await t.tap(find.text('Lupakan'));
    await t.pumpAndSettle();
    await t.tap(find.widgetWithText(FilledButton, 'Lupakan'));
    await t.pumpAndSettle();
    expect(calls.last.method, 'forget');
    expect(calls.last.arguments, pc['id']);
  });

  testWidgets('Navigasi layar kecil dan skala teks 150%', (t) async {
    t.view.devicePixelRatio = 1;
    t.view.physicalSize = const Size(320, 568);
    t.platformDispatcher.textScaleFactorTestValue = 1.5;
    addTearDown(t.view.reset);
    addTearDown(t.platformDispatcher.clearTextScaleFactorTestValue);
    await t.pumpWidget(const HibikiApp());
    await t.pumpAndSettle();
    await t.tap(find.byTooltip('Pindai QR pairing'));
    await update(t, 'verify');
    await t.tap(find.text('Pengaturan'));
    await t.pumpAndSettle();
    expect(t.takeException(), isNull);
  });
}
