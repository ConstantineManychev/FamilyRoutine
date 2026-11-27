import 'dart:io';
import 'dart:typed_data';

import 'package:path_provider/path_provider.dart';
import 'package:share_plus/share_plus.dart';

Future<void> saveBytes(Uint8List aBytes, String aFileName, String aMime) async
{
  final directory = await getTemporaryDirectory();
  final file = File('${directory.path}${Platform.pathSeparator}$aFileName');
  await file.writeAsBytes(aBytes, flush: true);
  await SharePlus.instance.share(ShareParams(
    files: [XFile(file.path, mimeType: aMime, name: aFileName)],
    fileNameOverrides: [aFileName],
  ));
}
