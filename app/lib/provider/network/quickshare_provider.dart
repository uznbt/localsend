import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart' show TargetPlatform;
import 'package:flutter/material.dart' show showDialog;

import 'package:localsend_app/gen/strings.g.dart';
import 'package:localsend_app/model/cross_file.dart';
import 'package:localsend_app/provider/settings_provider.dart';
import 'package:localsend_app/util/native/directories.dart';
import 'package:localsend_app/util/native/platform_check.dart';
import 'package:localsend_app/util/ui/snackbar.dart';
import 'package:localsend_app/widget/dialogs/quick_share_consent_dialog.dart';
import 'package:localsend_isolates/model/device.dart';
import 'package:localsend_isolates/model/file_type.dart';
import 'package:localsend_isolates/rust/api/cancel.dart' as rust_cancel;
import 'package:localsend_isolates/rust/api/quickshare.dart' as rust;
import 'package:logging/logging.dart';
import 'package:path_provider/path_provider.dart' as path_provider;
import 'package:refena_flutter/refena_flutter.dart';
import 'package:routerino/routerino.dart';

final _logger = Logger('QuickShare');

/// The port the Quick Share receiver listens on: the protocol's default, and
/// the one users open in their firewall for the CLI.
const quickSharePort = 53318;

/// Runs the Google Quick Share (Nearby Share) stack next to the LocalSend
/// server and discovery: it advertises this device over mDNS, browses for
/// receivers and answers incoming transfers.
///
/// Quick Share is a separate protocol with its own transport, so its devices
/// are not part of [nearbyDevicesProvider]; they are exposed here and the send
/// tab adds them to the device list.
final quickShareProvider = NotifierProvider<QuickShareService, QuickShareState>((ref) {
  return QuickShareService();
});

class QuickShareState {
  /// Whether the receiver and the mDNS discovery are running.
  final bool running;

  /// This device's Quick Share endpoint ID, `null` while stopped.
  final String? endpointId;

  /// Discovered receivers, keyed by endpoint ID.
  final Map<String, Device> devices;

  const QuickShareState({
    required this.running,
    required this.endpointId,
    required this.devices,
  });

  static const initial = QuickShareState(running: false, endpointId: null, devices: {});

  QuickShareState copyWith({
    bool? running,
    String? endpointId,
    Map<String, Device>? devices,
  }) {
    return QuickShareState(
      running: running ?? this.running,
      endpointId: endpointId ?? this.endpointId,
      devices: devices ?? this.devices,
    );
  }
}

class QuickShareService extends Notifier<QuickShareState> {
  rust.RsQuickShare? _stack;
  StreamSubscription<rust.RsQuickShareEvent>? _subscription;

  /// The Rust side of the discovered devices, so a transfer target does not
  /// have to be rebuilt from the app model.
  final _rustDevices = <String, rust.RsQuickShareDevice>{};

  /// Cancellation tokens of the running sends, keyed by the session ID the
  /// send provider uses.
  final _sendTokens = <String, rust_cancel.RsCancellationToken>{};

  @override
  QuickShareState init() => QuickShareState.initial;

  /// Starts the receiver and the discovery from the current settings.
  /// Does nothing when already running.
  Future<void> start() async {
    if (_stack != null) {
      return;
    }

    final settings = ref.read(settingsProvider);
    final saveDir = await _saveDirectory(settings.destination);

    try {
      final stack = await rust.startQuickshare(
        alias: settings.alias,
        deviceType: _deviceTypeCode(settings.deviceType),
        port: quickSharePort,
        saveDir: saveDir,
        advertise: true,
      );
      _stack = stack;
      state = state.copyWith(running: true, endpointId: await stack.endpointId());
      _subscription = stack.listen().listen(_onEvent, onError: _onError, onDone: _onDone);
    } catch (e) {
      _logger.warning('Could not start Quick Share', e);
      state = state.copyWith(running: false, endpointId: null);
    }
  }

  /// Where received files are written. The platform download directory is used
  /// where it is writable directly; on Android and iOS the app documents
  /// directory is used instead, because Downloads needs the SAF/gallery flow
  /// of the LocalSend server, which has no counterpart here.
  Future<String> _saveDirectory(String? destination) async {
    if (destination != null) {
      return destination;
    }
    if (checkPlatform([TargetPlatform.android, TargetPlatform.iOS])) {
      final dir = await path_provider.getApplicationDocumentsDirectory();
      return dir.path;
    }
    return getDefaultDestinationDirectory();
  }

  /// Restarts the stack, e.g. after the alias or the destination changed.
  Future<void> restart() async {
    await stop();
    await start();
  }

  Future<void> stop() async {
    _rustDevices.clear();
    for (final token in _sendTokens.values) {
      token.cancel();
    }
    _sendTokens.clear();
    final stack = _stack;
    final subscription = _subscription;
    _stack = null;
    _subscription = null;
    state = state.copyWith(running: false, endpointId: null, devices: const {});
    // The Rust event stream only ends when the stack is stopped: stop first,
    // then cancelling the subscription returns instead of waiting forever.
    if (stack != null) {
      await stack.stop();
    }
    await subscription?.cancel();
  }

  /// The Rust device behind a [QuickShareChannel], for [sendToEndpoint].
  rust.RsQuickShareDevice? rustDevice(String endpointId) => _rustDevices[endpointId];

  /// Cancels the send of [sessionId], if any.
  void cancelSend(String sessionId) {
    _sendTokens.remove(sessionId)?.cancel();
  }

  /// Sends [files] to the device with [endpointId].
  ///
  /// [onPin] receives the PIN the receiver shows: comparing both screens is
  /// the only authentication the protocol has. Progress is reported as bytes
  /// of the announced payloads. Completes when the transfer finished, failed
  /// or was cancelled.
  Future<QuickShareSendResult> sendToEndpoint({
    required String endpointId,
    required List<CrossFile> files,
    required String cacheDirectory,
    void Function(String pin)? onPin,
    void Function(int transferred, int total)? onProgress,
    String? sessionId,
  }) async {
    final stack = _stack;
    final device = _rustDevices[endpointId];
    if (stack == null) {
      return const QuickShareSendResult.failed('Quick Share is not running');
    }
    if (device == null) {
      return const QuickShareSendResult.failed('The device is not available anymore');
    }

    final items = <rust.RsQuickShareSendItem>[];
    try {
      for (final file in files) {
        if (file.fileType == FileType.text && file.bytes != null) {
          items.add(rust.RsQuickShareSendItem.text(utf8.decode(file.bytes!)));
        } else if (file.path != null) {
          items.add(rust.RsQuickShareSendItem.file(file.path!));
        } else if (file.bytes != null) {
          // Only in memory (e.g. an edited image): Quick Share reads files.
          final path = '$cacheDirectory/quickshare-${DateTime.now().microsecondsSinceEpoch}-${file.name}';
          await File(path).writeAsBytes(file.bytes!);
          items.add(rust.RsQuickShareSendItem.file(path));
        }
      }
    } catch (e) {
      return QuickShareSendResult.failed(e.toString());
    }

    if (items.isEmpty) {
      return const QuickShareSendResult.failed('Nothing to send');
    }

    final cancel = rust_cancel.createCancellationToken();
    if (sessionId != null) {
      _sendTokens[sessionId] = cancel;
    }
    try {
      await for (final event in stack.send(device: device, items: items, cancel: cancel)) {
        switch (event) {
          case rust.RsQuickShareSendEvent_Connected(:final pin):
            onPin?.call(pin);
          case rust.RsQuickShareSendEvent_Progress(:final transferred, :final total):
            onProgress?.call(transferred.toInt(), total.toInt());
          case rust.RsQuickShareSendEvent_Finished():
            return const QuickShareSendResult.finished();
          case rust.RsQuickShareSendEvent_Failed(:final field0):
            return QuickShareSendResult.failed(field0);
        }
      }
      return const QuickShareSendResult.failed('The receiver closed the connection');
    } catch (e) {
      return QuickShareSendResult.failed(e.toString());
    } finally {
      if (sessionId != null) {
        _sendTokens.remove(sessionId);
      }
    }
  }

  void _onEvent(rust.RsQuickShareEvent event) {
    switch (event) {
      case rust.RsQuickShareEvent_Device(:final field0):
        _rustDevices[field0.endpointId] = field0;
        final device = _toDevice(field0);
        final existing = state.devices[field0.endpointId];
        // mDNS resolves a device again on every announcement; only rebuild the
        // list when what the tile shows actually changed.
        if (existing != null && existing.alias == device.alias && existing.ip == device.ip && existing.port == device.port) {
          return;
        }
        state = state.copyWith(devices: {...state.devices, field0.endpointId: device});
      case rust.RsQuickShareEvent_DeviceLost(:final endpointId):
        _rustDevices.remove(endpointId);
        state = state.copyWith(devices: {...state.devices}..remove(endpointId));
      case rust.RsQuickShareEvent_Introduction(:final connectionId, :final peerAlias, :final pin, :final files):
        unawaited(
          _handleIntroduction(
            connectionId: connectionId,
            peerAlias: peerAlias,
            pin: pin,
            fileNames: files.map((file) => file.name).toList(),
          ),
        );
      case rust.RsQuickShareEvent_Progress(:final connectionId, :final transferred, :final total):
        _logger.fine('Receiver progress of $connectionId: $transferred/$total');
      case rust.RsQuickShareEvent_FileReceived(:final file):
        _logger.info('Received ${file.name} from Quick Share into ${file.path}');
      case rust.RsQuickShareEvent_Completed():
        Routerino.context.showSnackBar(t.quickShare.completed);
      case rust.RsQuickShareEvent_Failed(:final error):
        _logger.warning('Quick Share receive failed: $error');
        Routerino.context.showSnackBar(t.quickShare.failed(error: error));
      case rust.RsQuickShareEvent_DiscoveryFailed(:final field0):
        _logger.warning('Quick Share discovery stopped: $field0');
    }
  }

  /// Asks the user about one incoming transfer and answers the sender.
  Future<void> _handleIntroduction({
    required BigInt connectionId,
    required String peerAlias,
    required String pin,
    required List<String> fileNames,
  }) async {
    final stack = _stack;
    if (stack == null) {
      return;
    }

    // Quick save accepts everything without asking, like the LocalSend server
    // does. The PIN is not verified in that case, so it is only for the
    // transfer list.
    final accepted = ref.read(settingsProvider).quickSave
        ? true
        : await showDialog<bool>(
            context: Routerino.context,
            builder: (_) => QuickShareConsentDialog(
              senderAlias: peerAlias,
              pin: pin,
              fileNames: fileNames,
            ),
          );
    final responded = await stack.respondIntroduction(connectionId: connectionId, accept: accepted ?? false);
    if (!responded) {
      _logger.warning('Quick Share transfer $connectionId is already gone');
    }
  }

  void _onError(Object error) {
    _logger.warning('Quick Share stream failed', error);
  }

  void _onDone() {
    _logger.info('Quick Share stream ended');
    if (_stack != null) {
      state = state.copyWith(running: false);
    }
  }

  Device _toDevice(rust.RsQuickShareDevice device) {
    return Device(
      signalingId: null,
      ip: device.addresses.isEmpty ? null : device.addresses.first,
      version: 'QuickShare',
      port: device.port,
      https: false,
      fingerprint: 'quickshare:${device.endpointId}',
      alias: device.name,
      deviceModel: null,
      deviceType: device.deviceType == 1 ? DeviceType.mobile : DeviceType.desktop,
      download: false,
      channels: [
        QuickShareChannel(
          endpointId: device.endpointId,
          addresses: device.addresses,
          port: device.port,
        ),
      ],
    );
  }

  int _deviceTypeCode(DeviceType? deviceType) {
    return switch (deviceType) {
      DeviceType.mobile => 1,
      _ => 3,
    };
  }
}

/// The outcome of [QuickShareService.sendToEndpoint].
class QuickShareSendResult {
  /// `null` when the transfer finished, otherwise why it did not.
  final String? error;

  const QuickShareSendResult.finished() : error = null;

  const QuickShareSendResult.failed(this.error);

  bool get isFinished => error == null;
}
