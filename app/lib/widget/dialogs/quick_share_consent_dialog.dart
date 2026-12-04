import 'package:flutter/material.dart';
import 'package:localsend_app/gen/strings.g.dart';

/// Asks the user whether to accept a Quick Share transfer.
///
/// The PIN is the only authentication Quick Share has: both devices derive it
/// from the UKEY2 handshake, so the user has to check that it matches the PIN
/// shown by the sending device.
class QuickShareConsentDialog extends StatelessWidget {
  final String senderAlias;
  final String pin;
  final List<String> fileNames;

  const QuickShareConsentDialog({
    required this.senderAlias,
    required this.pin,
    required this.fileNames,
    super.key,
  });

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: Row(
        children: [
          const Icon(Icons.share),
          const SizedBox(width: 8),
          Expanded(child: Text(t.quickShare.incomingTitle)),
        ],
      ),
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(t.quickShare.senderWantsToSend(count: fileNames.length, sender: senderAlias)),
          const SizedBox(height: 16),
          Container(
            width: double.infinity,
            padding: const EdgeInsets.all(12),
            decoration: BoxDecoration(
              color: Theme.of(context).colorScheme.secondaryContainer,
              borderRadius: BorderRadius.circular(8),
            ),
            child: Column(
              children: [
                Text(
                  t.quickShare.pin(pin: pin),
                  style: const TextStyle(fontSize: 24, fontWeight: FontWeight.bold, letterSpacing: 4),
                ),
                const SizedBox(height: 4),
                Text(t.quickShare.comparePin, textAlign: TextAlign.center, style: Theme.of(context).textTheme.bodySmall),
              ],
            ),
          ),
          if (fileNames.isNotEmpty) ...[
            const SizedBox(height: 16),
            ConstrainedBox(
              constraints: const BoxConstraints(maxHeight: 160),
              child: SingleChildScrollView(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    for (final name in fileNames.take(20)) Text('• $name', overflow: TextOverflow.ellipsis),
                    if (fileNames.length > 20) Text('… +${fileNames.length - 20}'),
                  ],
                ),
              ),
            ),
          ],
        ],
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(false),
          child: Text(t.general.decline),
        ),
        FilledButton(
          onPressed: () => Navigator.of(context).pop(true),
          child: Text(t.general.accept),
        ),
      ],
    );
  }
}
