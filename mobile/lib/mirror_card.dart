import 'package:material_ui/material_ui.dart';

import 'theme.dart';
import 'wifi.dart';

// Screen sharing and remote control each need their own approval on the phone.
class MirrorCard extends StatefulWidget {
  const MirrorCard(this.state, {super.key});

  final WifiState state;

  @override
  State<MirrorCard> createState() => _MirrorCardState();
}

class _MirrorCardState extends State<MirrorCard> with WidgetsBindingObserver {
  bool? selectedAudio;
  bool prompted = false;

  bool get audio =>
      widget.state.audio == 'available' &&
      (selectedAudio ?? widget.state.mirrorAudio ?? false);
  String get shareMethod => audio ? 'shareScreenAudio' : 'shareScreen';

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) {
      // Apply pending updates (including cancellations) before prompting.
      WidgetsBinding.instance.addPostFrameCallback((_) => promptIfReady());
      WidgetsBinding.instance.ensureVisualUpdate();
    }
  }

  void promptIfReady() {
    if (!mounted ||
        prompted ||
        WidgetsBinding.instance.lifecycleState != AppLifecycleState.resumed ||
        ModalRoute.isCurrentOf(context) != true) {
      return;
    }
    final state = widget.state;
    if (!state.connected || state.sharing || state.quickMirror != true) return;
    // The parent keys this subtree by request. Returning from Android must not
    // open the same consent dialog again, even before the service reports back.
    prompted = true;
    wifi.invokeMethod(shareMethod, state.mirror);
  }

  @override
  Widget build(BuildContext context) {
    final state = widget.state;
    final text = Theme.of(context).textTheme;
    final pc = state.peer!.name;
    final canControl = state.nativeControl || state.remote;
    final controlDetail = state.nativeControl
        ? 'PC dapat mengetuk, menggeser, dan menekan tombol lewat ADB. '
              'Jika Aksesibilitas aktif, PC juga dapat mengetik di kolom aktif (Android 13+) dan tetap mengendalikan HP jika input ADB ditolak.'
        : 'PC dapat mengetuk, menggeser, menekan tombol navigasi, dan mengetik di kolom aktif (Android 13+) lewat Aksesibilitas.';
    final quick = !state.sharing && state.quickMirror == true;
    if (quick && !prompted && ModalRoute.isCurrentOf(context) == true) {
      WidgetsBinding.instance.addPostFrameCallback((_) => promptIfReady());
    }
    final (title, detail, action, buttons) = switch ((
      state.sharing,
      state.control,
    )) {
      (false, _) when quick => (
        'Menunggu izin Android',
        audio
            ? 'Bagikan seluruh layar dan audio media ke $pc.'
            : 'Bagikan seluruh layar ke $pc.',
        null,
        {'Batalkan': 'stopMirror'},
      ),
      (false, _) => (
        'Bagikan layar ke $pc?',
        'PC dapat melihat seluruh layar HP, termasuk notifikasi dan informasi pribadi.',
        ('Bagikan layar', Icons.cast, shareMethod),
        {'Tolak': 'stopMirror'},
      ),
      (true, 'pending') => (
        '$pc meminta kendali HP',
        canControl ? controlDetail : 'Aktifkan Kendali Hibiki Link di pengaturan Aksesibilitas, lalu kembali ke sini.',
        canControl
            ? ('Izinkan kendali', Icons.touch_app, 'grantControl')
            : (
                'Buka Aksesibilitas',
                Icons.settings_accessibility,
                'accessibility',
              ),
        {'Tolak kendali': 'revokeControl'},
      ),
      (true, 'active') => (
        '$pc mengendalikan HP',
        controlDetail,
        null,
        {'Cabut kendali': 'revokeControl', 'Hentikan mirror': 'stopMirror'},
      ),
      _ => (
        state.adbMirror
            ? 'Layar dibagikan lewat ADB'
            : 'Layar sedang dibagikan',
        '$pc dapat melihat layar Anda lewat ${state.usb ? 'kabel USB' : 'Wi-Fi'}.',
        null,
        {'Hentikan mirror': 'stopMirror'},
      ),
    };
    void call(String method) {
      prompted = true;
      wifi.invokeMethod(method, state.mirror);
    }

    return Card(
      color: colors.secondaryContainer,
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: 10,
          children: [
            Text(title, style: text.titleMedium),
            Text(detail),
            if (!quick && state.audio == 'available')
              SwitchListTile(
                contentPadding: EdgeInsets.zero,
                title: const Text('Sertakan audio HP'),
                subtitle: Text(
                  'Media HP akan dibisukan dan terdengar di PC. Izin mikrofon diperlukan untuk audio internal saja. Pilihan ini diingat untuk $pc.',
                  style: text.bodySmall,
                ),
                value: audio,
                onChanged: (value) => setState(() => selectedAudio = value),
              ),
            if (state.audio == 'active')
              Text(
                state.adbMirror ? 'Audio HP dialihkan ke PC lewat ADB.' : 'Audio media dan game dikirim ke PC. Tekan volume naik untuk mendengar suara di HP juga.',
              ),
            if (state.audio == 'unavailable')
              const Text('Audio tidak tersedia. Layar tetap dibagikan.'),
            Wrap(
              spacing: 8,
              runSpacing: 8,
              children: [
                if (action case (final label, final icon, final method))
                  FilledButton.icon(
                    onPressed: () => call(method),
                    icon: Icon(icon),
                    label: Text(label),
                  ),
                for (final MapEntry(:key, :value) in buttons.entries)
                  OutlinedButton(
                    onPressed: () => call(value),
                    child: Text(key),
                  ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
