import 'dart:typed_data';

Future<void> saveBytes(Uint8List aBytes, String aFileName, String aMime) =>
    Future.error(UnsupportedError('File saving is not supported on this platform'));
