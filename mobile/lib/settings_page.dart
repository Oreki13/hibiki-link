import 'package:material_ui/material_ui.dart';

import 'notification_settings.dart';
import 'theme.dart';
import 'wifi.dart';

class SettingsPage extends StatelessWidget {
  const SettingsPage({required this.state, required this.onScan, super.key});
  final WifiState state;
  final VoidCallback onScan;

  Widget section(BuildContext context, String title, List<Widget> rows) =>
      Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: 8,
        children: [
          Text(title, style: Theme.of(context).textTheme.titleMedium),
          Card(child: Column(children: rows)),
        ],
      );

  Future<void> forget(BuildContext context, Desktop pc) async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('Lupakan desktop?'),
        content: Text(
          '${pc.name} akan dihapus dari HP. Pindai ulang QR untuk memasangkannya lagi. Jika offline, cabut juga akses HP di PC.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context),
            child: const Text('Batal'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: const Text('Lupakan'),
          ),
        ],
      ),
    );
    if (confirmed == true) await wifi.invokeMethod('forget', pc.id);
  }

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: 12,
      children: [
        section(context, 'Identitas Perangkat', [
          ListTile(
            leading: const Icon(Icons.badge_outlined),
            title: const Text('Nama tampil di desktop'),
            subtitle: Text(state.deviceName ?? 'HP Android'),
          ),
        ]),
        section(context, 'Layanan & Koneksi', [
          ListTile(
            leading: const Icon(Icons.link),
            title: const Text('Layanan latar belakang'),
            subtitle: Text(
              state.connected
                  ? 'Aktif · ${state.route}'
                  : 'Aktif setelah HP terhubung ke desktop',
            ),
          ),
        ]),
        section(context, 'Privasi & Mirror', [
          if (state.connected && state.quickMirror != null) ...[
            SwitchListTile(
              title: const Text('Langsung buka izin Android'),
              subtitle: Text(
                'Izinkan mirror langsung lewat ADB untuk ${state.peer!.name}. Tanpa ADB, langsung buka izin Android. Matikan untuk selalu meninjau permintaan.',
              ),
              value: state.quickMirror!,
              onChanged: (_) =>
                  wifi.invokeMethod('toggleQuickMirror', state.peer!.id),
            ),
            const Divider(height: 1),
            if (state.mirrorAudio case final enabled?) ...[
              SwitchListTile(
                title: const Text('Sertakan audio HP'),
                subtitle: Text(
                  'Teruskan audio media dan game ke ${state.peer!.name} pada mirror berikutnya. Media di HP akan dibisukan.',
                ),
                value: enabled,
                onChanged: (_) =>
                    wifi.invokeMethod('toggleMirrorAudio', state.peer!.id),
              ),
              const Divider(height: 1),
            ],
          ],
          ListTile(
            leading: const Icon(Icons.notifications_active_outlined),
            title: const Text('Akses notifikasi'),
            subtitle: Text(state.access ? 'Diizinkan' : 'Perlu izin Android'),
            trailing: const Icon(Icons.open_in_new, size: 18),
            onTap: () => wifi.invokeMethod('access'),
          ),
          const Divider(height: 1),
          ListTile(
            leading: const Icon(Icons.notifications_none),
            title: const Text('Aplikasi yang diteruskan'),
            subtitle: Text(
              state.connected
                  ? 'Atur aplikasi dan isi pesan untuk PC ini'
                  : 'Hubungkan desktop untuk mengatur aplikasi',
            ),
            trailing: const Icon(Icons.chevron_right),
            enabled: state.connected,
            onTap: !state.connected
                ? null
                : () => Navigator.of(context).push(
                    MaterialPageRoute<void>(
                      builder: (_) => NotificationSettings(state: state),
                    ),
                  ),
          ),
          const Divider(height: 1),
          ListTile(
            leading: const Icon(Icons.touch_app_outlined),
            title: const Text('Kendali dari desktop'),
            subtitle: Text(
              state.remote
                  ? 'Aksesibilitas aktif'
                  : 'Aksesibilitas untuk keyboard dan kendali tanpa ADB',
            ),
            trailing: const Icon(Icons.open_in_new, size: 18),
            onTap: () => wifi.invokeMethod('accessibility'),
          ),
        ]),
        Text('Desktop tepercaya', style: text.titleLarge),
        if (state.devices.isEmpty)
          const Text('Belum ada desktop yang dipasangkan.'),
        for (final pc in state.devices)
          Card(
            child: Padding(
              padding: const EdgeInsets.all(16),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                spacing: 8,
                children: [
                  Text(pc.name, style: text.titleMedium),
                  Text('${pc.ip} · ${pc.id.substring(0, 8)}', style: mono),
                  Wrap(
                    spacing: 8,
                    children: [
                      if (state.connected && state.peer?.id == pc.id)
                        OutlinedButton(
                          onPressed: () => wifi.invokeMethod('disconnect'),
                          child: const Text('Putuskan'),
                        )
                      else
                        FilledButton.tonal(
                          onPressed: state.busy
                              ? null
                              : () => wifi.invokeMethod('connect', pc.id),
                          child: const Text('Hubungkan'),
                        ),
                      TextButton(
                        onPressed: () => forget(context, pc),
                        style: TextButton.styleFrom(
                          foregroundColor: colors.error,
                        ),
                        child: const Text('Lupakan'),
                      ),
                    ],
                  ),
                ],
              ),
            ),
          ),
        FilledButton.icon(
          onPressed: state.busy ? null : onScan,
          icon: const Icon(Icons.qr_code_scanner),
          label: const Text('Tambah desktop'),
        ),
        Text(
          'Gunakan Wi-Fi yang sama dengan PC. Jika alamat IP berubah, pindai QR baru untuk memperbaruinya. Dengan kabel USB dan USB debugging aktif, Hubungkan memakai kabel lebih dulu. Jika relay aktif di PC, HP memakainya saat PC tidak terjangkau.',
          style: text.bodySmall,
        ),
        if (state.appVersion case final version?)
          Text('Versi $version · Lokal TLS', style: mono),
      ],
    );
  }
}
