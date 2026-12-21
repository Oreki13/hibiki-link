import 'package:material_ui/material_ui.dart';
import 'package:mobile_scanner/mobile_scanner.dart';

import 'components.dart';
import 'theme.dart';
import 'wifi.dart';

class PairingPage extends StatefulWidget {
  const PairingPage({required this.state, super.key});
  final WifiState state;
  @override
  State<PairingPage> createState() => _PairingPageState();
}

class _PairingPageState extends State<PairingPage> {
  bool scanning = false;

  void scan(String raw) {
    if (!scanning) return;
    setState(() => scanning = false);
    wifi.invokeMethod('scan', raw);
  }

  @override
  Widget build(BuildContext context) {
    final state = widget.state;
    final text = Theme.of(context).textTheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: 16,
      children: [
        Card(
          color: colors.surfaceContainerLowest,
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(12),
            side: BorderSide(color: colors.outlineVariant),
          ),
          child: Padding(
            padding: const EdgeInsets.all(20),
            child: Column(
              spacing: 16,
              children: [
                if (state.busy) ...[
                  Text(state.peer?.name ?? 'Desktop', style: text.titleLarge),
                  Text(state.peer?.ip ?? '', style: mono),
                  if (state.code != null) ...[
                    Text(
                      'Cocokkan kode dengan desktop',
                      style: text.bodyMedium,
                    ),
                    Text(
                      state.code!,
                      style: mono.copyWith(
                        fontSize: 32,
                        letterSpacing: 4,
                        color: colors.primary,
                      ),
                    ),
                  ] else
                    const CircularProgressIndicator(),
                  if (state.phase == 'verify')
                    FilledButton(
                      onPressed: () =>
                          wifi.invokeMethod('approve', state.request),
                      child: const Text('Kode cocok'),
                    )
                  else
                    Text(
                      state.phase == 'waiting'
                          ? 'Menunggu persetujuan di desktop…'
                          : 'Menghubungkan…',
                    ),
                  OutlinedButton(
                    onPressed: () => wifi.invokeMethod('disconnect'),
                    child: const Text('Batal'),
                  ),
                ] else ...[
                  if (scanning)
                    _Camera(
                      onScan: scan,
                      onClose: () => setState(() => scanning = false),
                    )
                  else ...[
                    Icon(Icons.qr_code_2, size: 88, color: colors.primary),
                    Text('Pindai QR desktop', style: text.titleLarge),
                    FilledButton.icon(
                      onPressed: () => setState(() => scanning = true),
                      icon: const Icon(Icons.qr_code_scanner),
                      label: const Text('Buka kamera'),
                    ),
                  ],
                  Text(
                    'Di Hibiki Link desktop, buka Perangkat & pairing. Gunakan jaringan Wi-Fi yang sama.',
                    style: text.bodySmall,
                    textAlign: TextAlign.center,
                  ),
                ],
              ],
            ),
          ),
        ),
        const InfoCard(
          icon: Icons.verified_user_outlined,
          title: 'Verifikasi sekali saja',
          detail: 'Setujui di kedua layar hanya jika kode 6 digit sama. QR berlaku 120 detik dan hanya dapat dipakai sekali.',
        ),
      ],
    );
  }
}

class _Camera extends StatefulWidget {
  const _Camera({required this.onScan, required this.onClose});
  final ValueChanged<String> onScan;
  final VoidCallback onClose;
  @override
  State<_Camera> createState() => _CameraState();
}

class _CameraState extends State<_Camera> {
  final controller = MobileScannerController(
    formats: const [BarcodeFormat.qrCode],
  );

  @override
  void dispose() {
    controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return Column(
      spacing: 8,
      children: [
        SizedBox.square(
          dimension: 280,
          child: Container(
            clipBehavior: Clip.antiAlias,
            decoration: BoxDecoration(
              borderRadius: BorderRadius.circular(12),
              border: Border.all(color: colors.primary, width: 2),
            ),
            child: MobileScanner(
              controller: controller,
              onDetect: (capture) {
                final raw = capture.barcodes.firstOrNull?.rawValue;
                if (mounted && raw != null) widget.onScan(raw);
              },
              errorBuilder: (_, error) => Center(
                child: Text(
                  error.errorCode == MobileScannerErrorCode.permissionDenied
                      ? 'Izinkan kamera untuk Hibiki Link di pengaturan Android, lalu coba lagi.'
                      : 'Kamera tidak tersedia. Tutup kamera dan coba lagi.',
                  textAlign: TextAlign.center,
                ),
              ),
            ),
          ),
        ),
        Wrap(
          spacing: 8,
          children: [
            ValueListenableBuilder(
              valueListenable: controller,
              builder: (_, value, child) => FilledButton.tonalIcon(
                onPressed:
                    value.torchState == TorchState.unavailable ||
                        !value.isRunning
                    ? null
                    : controller.toggleTorch,
                icon: Icon(
                  value.torchState == TorchState.on
                      ? Icons.flashlight_on
                      : Icons.flashlight_off,
                ),
                label: const Text('Senter'),
              ),
            ),
            OutlinedButton(
              onPressed: widget.onClose,
              child: const Text('Tutup kamera'),
            ),
          ],
        ),
      ],
    );
  }
}
