import 'package:material_ui/material_ui.dart';

import 'wifi.dart';

class NotificationSettings extends StatefulWidget {
  const NotificationSettings({required this.state, super.key});
  final WifiState state;
  @override
  State<NotificationSettings> createState() => _NotificationSettingsState();
}

class _NotificationSettingsState extends State<NotificationSettings> {
  late final selected = {...widget.state.allowed};
  late bool content = widget.state.content;
  final apps = wifi.invokeListMethod<Map>('apps');
  String query = '';

  Future<void> save() async {
    await wifi.invokeMethod('configure', {
      'desktop': widget.state.peer!.id,
      'packages': selected.toList(),
      'content': content && selected.isNotEmpty,
    });
    if (mounted) Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    return Scaffold(
      appBar: AppBar(title: const Text('Pilih aplikasi')),
      body: SafeArea(
        child: FutureBuilder<List<Map>?>(
          future: apps,
          builder: (context, snapshot) {
            if (snapshot.hasError) {
              return const Center(
                child: Text('Gagal membaca daftar aplikasi.'),
              );
            }
            if (!snapshot.hasData) {
              return const Center(child: CircularProgressIndicator());
            }
            final rows = snapshot.data!
                .where(
                  (item) => '${item["name"]} ${item["package"]}'
                      .toLowerCase()
                      .contains(query),
                )
                .toList();
            return ListView(
              padding: const EdgeInsets.symmetric(horizontal: 16),
              children: [
                Text(
                  'Kirim ke ${widget.state.peer!.name}',
                  style: text.titleLarge,
                ),
                const SizedBox(height: 8),
                Text(
                  'Pilihan ini hanya berlaku untuk PC ini. Kosongkan pilihan untuk menghentikan penerusan.',
                  style: text.bodySmall,
                ),
                const SizedBox(height: 12),
                Card(
                  child: SwitchListTile(
                    title: const Text('Sertakan isi pesan'),
                    subtitle: Text(
                      'Judul dan isi dapat terlihat di desktop. Jangan pilih aplikasi yang berisi data rahasia.',
                      style: text.bodySmall,
                    ),
                    value: content,
                    onChanged: (v) => setState(() => content = v),
                  ),
                ),
                const SizedBox(height: 12),
                TextField(
                  onChanged: (v) =>
                      setState(() => query = v.trim().toLowerCase()),
                  decoration: const InputDecoration(
                    prefixIcon: Icon(Icons.search),
                    hintText: 'Cari aplikasi',
                  ),
                ),
                Align(
                  alignment: Alignment.centerRight,
                  child: TextButton(
                    onPressed: selected.isEmpty
                        ? null
                        : () => setState(selected.clear),
                    child: const Text('Kosongkan pilihan'),
                  ),
                ),
                if (rows.isEmpty) const Text('Tidak ada aplikasi yang cocok.'),
                for (final row in rows)
                  CheckboxListTile(
                    title: Text(row['name']),
                    subtitle: Text(row['package'], style: text.bodySmall),
                    value: selected.contains(row['package']),
                    onChanged: (v) => setState(() {
                      if (v == true) {
                        selected.add(row['package']);
                      } else {
                        selected.remove(row['package']);
                      }
                    }),
                  ),
              ],
            );
          },
        ),
      ),
      bottomNavigationBar: SafeArea(
        child: Padding(
          padding: const EdgeInsets.all(16),
          child: FilledButton(
            onPressed: save,
            child: Text('Simpan (${selected.length})'),
          ),
        ),
      ),
    );
  }
}
