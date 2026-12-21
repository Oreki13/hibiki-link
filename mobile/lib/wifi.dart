import 'package:flutter/services.dart';

const wifi = MethodChannel('dev.gunzho.hibiki/wifi');

class Desktop {
  Desktop(Map data) : id = data['id'], name = data['name'], ip = data['ip'];
  final String id, name, ip;
}

class WifiState {
  WifiState([Map data = const {}])
    : phase = data['phase'] ?? 'idle',
      error = data['error'],
      transport = data['transport'],
      code = data['code'],
      deviceName = data['deviceName'],
      appVersion = data['appVersion'],
      request = data['request'],
      mirror = data['mirror'],
      quickMirror = data['quickMirror'],
      mirrorAudio = data['mirrorAudio'],
      sharing = data['sharing'] == true,
      audio = data['audio'],
      control = data['control'],
      remote = data['remote'] == true,
      access = data['access'] == true,
      content = data['content'] == true,
      allowed = Set<String>.from(data['allowed'] ?? const []),
      peer = data['peer'] == null ? null : Desktop(data['peer']),
      devices = [for (final item in data['devices'] ?? []) Desktop(item)];

  final String phase;
  final bool access, content, sharing, remote;
  final bool? quickMirror, mirrorAudio;
  final Set<String> allowed;
  final String? code, request, error, mirror, control, audio, transport;
  final String? deviceName, appVersion;
  final Desktop? peer;
  final List<Desktop> devices;
  bool get connected => phase == 'connected';
  bool get usb => transport == 'usb';
  bool get busy => phase != 'idle' && !connected;
}
