import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:dio/dio.dart';
import 'package:easy_localization/easy_localization.dart';
import 'package:family_routine/core/api_error.dart';
import 'package:family_routine/core/api_svc.dart';
import 'package:family_routine/core/file_save/file_save.dart';
import 'package:family_routine/core/token_store.dart';
import 'package:family_routine/domain/models.dart';
import 'package:family_routine/providers/api_prov.dart';
import 'package:family_routine/ui/common/app_theme.dart';
import 'package:family_routine/ui/finance/statement_dialog.dart';
import 'package:family_routine/ui/finance/wallet_scope.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:shared_preferences/shared_preferences.dart';

class _EnglishLoader extends AssetLoader
{
  const _EnglishLoader();

  @override
  Future<Map<String, dynamic>> load(String aPath, Locale aLocale) async =>
      jsonDecode(File('assets/i18n/en.json').readAsStringSync()) as Map<String, dynamic>;
}

class _StatementApi extends ApiSvc
{
  final List<(DateTime, DateTime, String?, String?, Map<String, String>)> calls = [];
  Object? failure;

  _StatementApi() : super(Dio(), TokenStore(const FlutterSecureStorage()));

  @override
  Future<Uint8List> downloadStatement({
    required DateTime aFrom,
    required DateTime aTo,
    required Map<String, String> aLabels,
    String? aAccountId,
    String? aOwnerId,
  }) async
  {
    calls.add((aFrom, aTo, aAccountId, aOwnerId, aLabels));
    final error = failure;
    if (error != null)
    {
      throw error;
    }
    return Uint8List.fromList([80, 75, 3, 4]);
  }
}

class _Host extends StatelessWidget
{
  final WalletScope scope;

  const _Host({required this.scope});

  @override
  Widget build(BuildContext aContext) => Scaffold(
        body: Center(
          child: ElevatedButton(
            onPressed: () => showStatementDialog(aContext, aScope: scope),
            child: const Text('open'),
          ),
        ),
      );
}

final List<AccountDto> _wallets = [
  AccountDto.fromJson({
    'id': 'w1',
    'user_id': 'u1',
    'name': 'Card',
    'curr_code': 'UAH',
    'curr_id': 'c1',
    'account_type': 'card',
    'is_own': true,
  }),
];

Widget _localized(Widget aChild, _StatementApi aApi, List<(Uint8List, String, String)> aSaved)
{
  return ProviderScope(
    overrides: [
      apiProv.overrideWithValue(aApi),
      sessionUserIdProv.overrideWithValue('u1'),
      walletsProv.overrideWith((aRef) async => _wallets),
      fileSaverProv.overrideWithValue((aBytes, aName, aMime) async => aSaved.add((aBytes, aName, aMime))),
    ],
    child: EasyLocalization(
      supportedLocales: const [Locale('en')],
      path: 'unused',
      assetLoader: const _EnglishLoader(),
      child: Builder(
        builder: (aContext) => MaterialApp(
          locale: aContext.locale,
          localizationsDelegates: aContext.localizationDelegates,
          supportedLocales: aContext.supportedLocales,
          theme: lightTheme,
          home: aChild,
        ),
      ),
    ),
  );
}

void main()
{
  setUpAll(() async
  {
    TestWidgetsFlutterBinding.ensureInitialized();
    SharedPreferences.setMockInitialValues({});
    EasyLocalization.logger.enableBuildModes = [];
    await EasyLocalization.ensureInitialized();
  });

  test('a month period covers whole days and names the file', ()
  {
    final november = StatementPeriod.month(DateTime(2026, 11, 17));
    expect(november.from, DateTime(2026, 11));
    expect(november.to, DateTime(2026, 12));
    expect(november.lastDay, DateTime(2026, 11, 30));
    expect(november.fileName, 'statement_2026-11-01_2026-11-30.xlsx');
    final december = StatementPeriod.month(DateTime(2026, 12, 3));
    expect(december.to, DateTime(2027));
    expect(statementMonths(DateTime(2026, 2, 10)).take(3).toList(), [DateTime(2026, 2), DateTime(2026, 1), DateTime(2025, 12)]);
  });

  test('a custom period includes its last day and is limited in length', ()
  {
    final period = StatementPeriod.days(DateTime(2026, 3, 5, 18), DateTime(2026, 3, 9, 7));
    expect(period.from, DateTime(2026, 3, 5));
    expect(period.to, DateTime(2026, 3, 10));
    expect(period.isValid, isTrue);
    expect(StatementPeriod.days(DateTime(2025, 1, 1), DateTime(2026, 1, 1)).isValid, isTrue);
    expect(StatementPeriod.days(DateTime(2025, 1, 1), DateTime(2026, 1, 2)).isValid, isFalse);
    expect(StatementPeriod.days(DateTime(2026, 3, 9), DateTime(2026, 3, 5)).isValid, isFalse);
  });

  test('labels sent to the server cover every key the workbook knows', ()
  {
    final source = File('../backend/src/services/statement.rs').readAsStringSync();
    final start = source.indexOf('const DEFAULT_LABELS');
    final table = source.substring(start, source.indexOf('];', start));
    final serverKeys = RegExp(r'\("([a-z_.]+)", ').allMatches(table).map((aMatch) => aMatch.group(1)!).toSet();
    final clientKeys = {
      ...statementLabelKeys,
      for (final category in TxCategory.values) 'cat.${category.name}',
      for (final unit in ItemUnit.values) 'unit.${unit.wire}',
    };
    expect(clientKeys, serverKeys);
  });

  test('byte error bodies still carry the server code', ()
  {
    final error = DioException(
      requestOptions: RequestOptions(path: '/api/finance/statement'),
      response: Response(
        requestOptions: RequestOptions(path: '/api/finance/statement'),
        statusCode: 409,
        data: utf8.encode('{"code":"STATEMENT_TOO_BIG"}'),
      ),
    );
    expect(ApiException.from(error).code, 'STATEMENT_TOO_BIG');
  });

  testWidgets('the dialog downloads the current month for the chosen wallet with localized labels', (aTester) async
  {
    final api = _StatementApi();
    final saved = <(Uint8List, String, String)>[];
    await aTester.pumpWidget(_localized(const _Host(scope: WalletScope('w1')), api, saved));
    await aTester.pumpAndSettle();
    await aTester.tap(find.text('open'));
    await aTester.pumpAndSettle();

    expect(find.text('Excel statement'), findsOneWidget);
    await aTester.tap(find.byKey(const ValueKey('statement.download')));
    await aTester.pumpAndSettle();

    final now = DateTime.now();
    final call = api.calls.single;
    expect(call.$1, DateTime(now.year, now.month));
    expect(call.$2, DateTime(now.year, now.month + 1));
    expect(call.$3, 'w1');
    expect(call.$4, isNull);
    expect(call.$5['col_barcode'], 'Barcode');
    expect(call.$5['cat.groceries'], 'Groceries');
    expect(call.$5['unit.square_meter'], 'm²');
    expect(call.$5['date_format'], 'yyyy-mm-dd hh:mm');
    expect(saved.single.$2, StatementPeriod.month(now).fileName);
    expect(saved.single.$3, xlsxMime);
    expect(find.text('Excel statement'), findsNothing);
    expect(find.textContaining('Statement ready'), findsOneWidget);
    expect(aTester.takeException(), isNull);
  });

  testWidgets('a refused statement keeps the dialog open with the reason', (aTester) async
  {
    final api = _StatementApi()..failure = const ApiException(statusCode: 409, code: 'STATEMENT_TOO_BIG');
    final saved = <(Uint8List, String, String)>[];
    await aTester.pumpWidget(_localized(const _Host(scope: WalletScope(null)), api, saved));
    await aTester.pumpAndSettle();
    await aTester.tap(find.text('open'));
    await aTester.pumpAndSettle();
    await aTester.tap(find.byKey(const ValueKey('statement.download')));
    await aTester.pumpAndSettle();

    expect(saved, isEmpty);
    expect(find.text('Excel statement'), findsOneWidget);
    expect(find.textContaining('Too many transactions'), findsOneWidget);
    await aTester.tap(find.text('Period'));
    await aTester.pumpAndSettle();
    expect(find.byKey(const ValueKey('statement.range')), findsOneWidget);
    expect(aTester.takeException(), isNull);
  });
}
