import 'package:material_ui/material_ui.dart';

import 'mirror_card.dart';
import 'pairing_page.dart';
import 'settings_page.dart';
import 'status_page.dart';
import 'theme.dart';
import 'wifi.dart';

void main() => runApp(const HibikiApp());

class HibikiApp extends StatelessWidget {
  const HibikiApp({super.key});

  @override
  Widget build(BuildContext context) => MaterialApp(
    title: 'Hibiki Link',
    debugShowCheckedModeBanner: false,
    theme: hibikiTheme,
    locale: const Locale('id'),
    supportedLocales: const [Locale('id')],
    localizationsDelegates: GlobalMaterialLocalizations.delegates,
    home: const _Home(),
  );
}

class _Home extends StatefulWidget {
  const _Home();
  @override
  State<_Home> createState() => _HomeState();
}

class _HomeState extends State<_Home> with WidgetsBindingObserver {
  int tab = 0;
  WifiState state = WifiState();

  @override
  void initState() {
    super.initState();
    wifi.setMethodCallHandler((call) async {
      if (!mounted || call.method != 'state') return;
      final next = WifiState(call.arguments);
      setState(() {
        if (next.connected &&
            (!state.connected || next.mirror != state.mirror)) {
          tab = 0;
        }
        state = next;
      });
    });
    WidgetsBinding.instance.addObserver(this);
    wifi.invokeMethod('status');
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    // Access may have changed in Android settings.
    if (state == AppLifecycleState.resumed) wifi.invokeMethod('resume');
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    wifi.setMethodCallHandler(null);
    super.dispose();
  }

  void selectTab(int index) {
    if (tab == 1 && index != 1 && state.busy) wifi.invokeMethod('disconnect');
    setState(() => tab = index);
  }

  void openScanner() => selectTab(1);

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    final page = switch (tab) {
      0 => StatusPage(
        state: state,
        onScan: openScanner,
        onSettings: () => selectTab(2),
      ),
      1 => PairingPage(state: state),
      _ => SettingsPage(state: state, onScan: openScanner),
    };
    return Scaffold(
      appBar: AppBar(
        title: Row(
          spacing: 8,
          children: [
            CircleAvatar(
              backgroundColor: colors.secondaryContainer,
              foregroundColor: colors.onSecondaryContainer,
              child: const Icon(Icons.phonelink, size: 22),
            ),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text('Hibiki Link', style: text.titleLarge),
                  Text(
                    state.usb ? 'Kabel USB' : 'Wi-Fi lokal',
                    style: text.bodySmall,
                  ),
                ],
              ),
            ),
            IconButton.filledTonal(
              tooltip: 'Pindai QR pairing',
              onPressed: openScanner,
              style: IconButton.styleFrom(
                backgroundColor: colors.surfaceContainerHigh,
                foregroundColor: colors.onSurface,
              ),
              icon: const Icon(Icons.qr_code_scanner, size: 21),
            ),
          ],
        ),
      ),
      body: SafeArea(
        top: false,
        bottom: false,
        child: Align(
          alignment: Alignment.topCenter,
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 560),
            child: SingleChildScrollView(
              key: ValueKey(state.mirror),
              padding: const EdgeInsets.fromLTRB(16, 0, 16, 24),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                spacing: 12,
                children: [
                  if (state.error != null)
                    Text(
                      state.error!,
                      style: text.bodyMedium!.copyWith(color: colors.error),
                    ),
                  if (state.mirror != null) MirrorCard(state),
                  page,
                ],
              ),
            ),
          ),
        ),
      ),
      bottomNavigationBar: NavigationBar(
        selectedIndex: tab,
        onDestinationSelected: selectTab,
        destinations: const [
          NavigationDestination(icon: Icon(Icons.devices), label: 'Status'),
          NavigationDestination(
            icon: Icon(Icons.qr_code_scanner),
            label: 'Pindai QR',
          ),
          NavigationDestination(icon: Icon(Icons.tune), label: 'Pengaturan'),
        ],
      ),
    );
  }
}
