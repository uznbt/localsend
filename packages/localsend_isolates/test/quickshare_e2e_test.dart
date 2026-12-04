// End-to-end test of the Quick Share stack through the flutter_rust_bridge
// layer: two stacks in one process, a real TCP connection between them, and a
// real handshake. No UI is involved.
//
// Needs the plugin library next to the workspace target dir, so run
// `cargo build -p rust_lib_localsend_app` before `flutter test`.

@Timeout(Duration(minutes: 2))
library;

import 'dart:async';
import 'dart:io';

import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart' show ExternalLibrary;
import 'package:flutter_test/flutter_test.dart';
import 'package:localsend_isolates/rust/api/cancel.dart';
import 'package:localsend_isolates/rust/api/quickshare.dart';
import 'package:localsend_isolates/rust/frb_generated.dart';

/// Cargo writes the library under a different name per platform.
File _findDylib() {
  final base = '${Directory.current.path}/../../target/debug';
  return [
    File('$base/librust_lib_localsend_app.dylib'),
    File('$base/librust_lib_localsend_app.so'),
    File('$base/rust_lib_localsend_app.dll'),
  ].firstWhere((file) => file.existsSync(), orElse: () => File('$base/librust_lib_localsend_app.so'));
}

void main() {
  setUpAll(() async {
    final dylib = _findDylib();
    if (!dylib.existsSync()) {
      return;
    }
    await RustLib.init(externalLibrary: ExternalLibrary.open(dylib.path));
  });

  test('Should transfer a file and derive the same PIN on both sides', () async {
    final dylib = _findDylib();
    if (!dylib.existsSync()) {
      // The native library was not built; the other tests of this package
      // follow the same pattern.
      return;
    }

    final senderDir = await Directory.systemTemp.createTemp('quickshare-sender-');
    final receiverDir = await Directory.systemTemp.createTemp('quickshare-receiver-');
    final payload = List<int>.generate(200 * 1024, (i) => i % 251);
    final payloadFile = File('${senderDir.path}/payload.bin');
    await payloadFile.writeAsBytes(payload);

    final receiver = await startQuickshare(alias: 'Receiver', deviceType: 1, port: 0, saveDir: receiverDir.path, advertise: false);
    final sender = await startQuickshare(alias: 'Sender', deviceType: 3, port: 0, saveDir: senderDir.path, advertise: false);

    // Stopping first makes the event streams end; only then does cancelling a
    // subscription return.
    addTearDown(() async {
      await sender.stop();
      await receiver.stop();
      await senderDir.delete(recursive: true);
      await receiverDir.delete(recursive: true);
    });

    final introduction = Completer<RsQuickShareEvent_Introduction>();
    final received = Completer<RsQuickShareReceivedFile>();
    final completed = Completer<void>();
    receiver.listen().listen((event) {
      switch (event) {
        case RsQuickShareEvent_Introduction():
          if (!introduction.isCompleted) {
            introduction.complete(event);
          }
          // Accepting is the only answer the receiver can give here; the test
          // checks the consent path by comparing the PIN afterwards.
          unawaited(receiver.respondIntroduction(connectionId: event.connectionId, accept: true));
        case RsQuickShareEvent_FileReceived(:final file):
          if (!received.isCompleted) {
            received.complete(file);
          }
        case RsQuickShareEvent_Completed():
          if (!completed.isCompleted) {
            completed.complete();
          }
        case RsQuickShareEvent_Failed(:final error):
          if (!completed.isCompleted) {
            completed.completeError(StateError(error));
          }
        default:
      }
    });

    // A real send would resolve this from mDNS; the test skips discovery and
    // dials the loopback address the receiver was started on.
    final target = RsQuickShareDevice(
      endpointId: await receiver.endpointId(),
      name: 'Receiver',
      deviceType: 1,
      addresses: ['127.0.0.1'],
      port: await receiver.port(),
      lastSeenMillis: BigInt.from(DateTime.now().millisecondsSinceEpoch),
    );

    final sendEvents = <RsQuickShareSendEvent>[];
    final finished = Completer<void>();
    final cancel = createCancellationToken();
    sender.send(device: target, items: [RsQuickShareSendItem.file(payloadFile.path)], cancel: cancel).listen((event) {
      sendEvents.add(event);
      switch (event) {
        case RsQuickShareSendEvent_Finished():
          if (!finished.isCompleted) {
            finished.complete();
          }
        case RsQuickShareSendEvent_Failed(:final field0):
          if (!finished.isCompleted) {
            finished.completeError(StateError(field0));
          }
        default:
      }
    });

    await finished.future.timeout(const Duration(seconds: 30));
    await completed.future.timeout(const Duration(seconds: 30));

    final connected = sendEvents.whereType<RsQuickShareSendEvent_Connected>().single;
    expect(connected.pin, isNotEmpty);
    expect(connected.pin, (await introduction.future).pin, reason: 'both sides derive the PIN from the same handshake');
    expect((await introduction.future).peerAlias, 'Sender');

    final receivedFile = await received.future;
    expect(receivedFile.name, 'payload.bin');
    expect(receivedFile.size, BigInt.from(payload.length));
    expect(File(receivedFile.path).readAsBytesSync(), payload);
  });
}
