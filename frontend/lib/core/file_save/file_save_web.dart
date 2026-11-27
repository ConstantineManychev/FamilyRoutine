import 'dart:js_interop';
import 'dart:typed_data';

import 'package:web/web.dart' as web;

const Duration _revokeDelay = Duration(minutes: 1);

Future<void> saveBytes(Uint8List aBytes, String aFileName, String aMime) async
{
  final blob = web.Blob([aBytes.toJS].toJS, web.BlobPropertyBag(type: aMime));
  final url = web.URL.createObjectURL(blob);
  final anchor = web.HTMLAnchorElement()
    ..href = url
    ..download = aFileName
    ..style.display = 'none';
  web.document.body?.append(anchor);
  anchor.click();
  anchor.remove();
  Future.delayed(_revokeDelay, () => web.URL.revokeObjectURL(url));
}
