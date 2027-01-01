import 'package:material_ui/material_ui.dart';

import 'components.dart';
import 'theme.dart';
import 'wifi.dart';
import 'notification_settings.dart';

class StatusPage extends StatelessWidget {
  const StatusPage({
    required this.state,
    required this.onScan,
    required this.onSettings,
    super.key,
  });

  final WifiState state;
  final VoidCallback onScan;
  final VoidCallback onSettings;

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    final desktop = state.peer ?? state.devices.firstOrNull;
    final connected = state.connected;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: 8,
      children: [
        Card(
          color: colors.surfaceContainerHigh,
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              spacing: 12,
              children: [
                Wrap(
                  alignment: WrapAlignment.spaceBetween,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  spacing: 8,
                  children: [
                    Text('Koneksi desktop', style: text.bodySmall),
                    StatusBadge(
                      connected
                          ? 'Terhubung'
                          : state.busy
                          ? 'Menghubungkan'
                          : 'Terputus',
                      warning: !connected,
                      dot: connected,
                    ),
                  ],
                ),
                Text(
                  desktop?.name ?? 'Pasangkan desktop pertama',
                  style: text.titleLarge,
                ),
                if (desktop != null)
                  Container(
                    decoration: BoxDecoration(
                      color: colors.surfaceContainer,
                      borderRadius: BorderRadius.circular(8),
                    ),
                    padding: const EdgeInsets.symmetric(
                      horizontal: 16,
                      vertical: 10,
                    ),
                    child: Row(
                      spacing: 8,
                      children: [
                        Icon(
                          state.usb
                              ? Icons.usb
                              : state.relay
                              ? Icons.public
                              : Icons.wifi,
                          size: 20,
                          color: colors.primary,
                        ),
                        Expanded(
                          child: Text(
                            state.usb
                                ? 'Kabel USB · ADB reverse'
                                : state.relay
                                ? 'Internet lewat relay'
                                : 'Wi-Fi · ${desktop.ip}',
                            style: mono,
                          ),
                        ),
                      ],
                    ),
                  )
                else
                  Text(
                    'Buka Perangkat & pairing di PC, lalu pindai QR dari jaringan Wi-Fi yang sama.',
                    style: text.bodyMedium,
                  ),
                FilledButton.tonalIcon(
                  onPressed: state.busy ? null : onScan,
                  icon: const Icon(Icons.qr_code_scanner),
                  label: const Text('Pindai QR'),
                ),
                if (connected || state.busy)
                  OutlinedButton(
                    onPressed: () => wifi.invokeMethod('disconnect'),
                    style: OutlinedButton.styleFrom(
                      foregroundColor: colors.error,
                    ),
                    child: Text(connected ? 'Putuskan' : 'Batal'),
                  )
                else if (desktop != null)
                  OutlinedButton(
                    onPressed: state.devices.length > 1
                        ? onSettings
                        : () => wifi.invokeMethod('connect', desktop.id),
                    child: Text(
                      state.devices.length > 1 ? 'Pilih desktop' : 'Hubungkan',
                    ),
                  ),
              ],
            ),
          ),
        ),
        TextButton(
          onPressed: onSettings,
          child: Text('Desktop tepercaya (${state.devices.length})'),
        ),
        Text('Notifikasi HP', style: text.titleMedium),
        InfoCard(
          icon: Icons.notifications_active_outlined,
          title: 'Akses notifikasi',
          badge: !state.access
              ? 'Perlu izin'
              : state.listening
              ? 'Aktif'
              : 'Menyambungkan',
          detail: !state.access
              ? 'Izinkan Hibiki Link membaca notifikasi agar bisa meneruskannya ke desktop.'
              : state.listening
              ? 'Android mengizinkan Hibiki Link membaca notifikasi. Hanya aplikasi pilihan dikirim ke PC.'
              : 'Izin sudah diberikan. Menunggu Android menyambungkan layanan notifikasi. Jika tidak berubah, matikan lalu nyalakan lagi aksesnya.',
          action: state.access && state.listening
              ? null
              : FilledButton(
                  onPressed: () => wifi.invokeMethod('access'),
                  child: const Text('Buka akses notifikasi'),
                ),
        ),
        Card(
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              spacing: 8,
              children: [
                Text(
                  connected
                      ? 'Kirim ke ${desktop!.name}'
                      : 'Penerusan notifikasi',
                  style: text.titleMedium,
                ),
                Text(
                  !connected
                      ? 'Hubungkan desktop untuk memilih aplikasi.'
                      : state.allowed.isEmpty
                      ? 'Belum ada aplikasi yang dipilih.'
                      : '${state.allowed.length} aplikasi dipilih · ${state.content ? "Pratinjau aktif" : "Isi disembunyikan"}',
                  style: text.bodySmall,
                ),
                if (connected)
                  FilledButton.tonalIcon(
                    onPressed: () => Navigator.push(
                      context,
                      MaterialPageRoute<void>(
                        builder: (_) => NotificationSettings(state: state),
                      ),
                    ),
                    icon: const Icon(Icons.tune),
                    label: const Text('Pilih aplikasi'),
                  ),
              ],
            ),
          ),
        ),
        const InfoCard(
          icon: Icons.qr_code_scanner,
          title: 'Kamera',
          detail: 'Hanya digunakan saat memindai QR. Gambar diproses di HP.',
        ),
      ],
    );
  }
}
