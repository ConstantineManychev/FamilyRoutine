import 'dart:typed_data';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'file_save_stub.dart'
    if (dart.library.js_interop) 'file_save_web.dart'
    if (dart.library.io) 'file_save_io.dart' as impl;

const String xlsxMime = 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet';

typedef FileSaver = Future<void> Function(Uint8List aBytes, String aFileName, String aMime);

final Provider<FileSaver> fileSaverProv = Provider<FileSaver>((_) => impl.saveBytes);
