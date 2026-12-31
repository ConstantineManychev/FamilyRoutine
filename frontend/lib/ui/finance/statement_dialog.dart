import 'package:easy_localization/easy_localization.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/file_save/file_save.dart';
import '../../domain/models.dart';
import '../../providers/api_prov.dart';
import '../common/app_icons.dart';
import '../common/app_theme.dart';
import '../common/feedback.dart';
import 'wallet_scope.dart';

const int maxStatementDays = 366;
const int _monthChoices = 24;

const List<String> statementLabelKeys = [
  'sheet_statement',
  'sheet_transfers',
  'sheet_purchases',
  'sheet_totals',
  'title',
  'transfers_title',
  'purchases_title',
  'totals_title',
  'period',
  'wallets',
  'all_wallets',
  'generated',
  'col_date',
  'col_wallet',
  'col_type',
  'col_category',
  'col_description',
  'col_income',
  'col_expense',
  'col_currency',
  'col_op_amount',
  'col_peer',
  'col_note',
  'col_barcode',
  'col_qty',
  'col_unit',
  'col_price',
  'col_item_sum',
  'col_from',
  'col_to',
  'col_debited',
  'col_credited',
  'col_store',
  'col_item',
  'col_transfers_in',
  'col_transfers_out',
  'col_change',
  'type_income',
  'type_expense',
  'type_transfer_in',
  'type_transfer_out',
  'type_cancelled_expense',
  'type_cancellation',
  'pending',
  'discount',
  'receipt_total',
  'by_wallet',
  'by_category',
  'total',
  'no_category',
  'date_format',
  'day_format',
];

enum StatementMode { month, custom }

class StatementPeriod
{
  final DateTime from;
  final DateTime to;

  const StatementPeriod(this.from, this.to);

  factory StatementPeriod.month(DateTime aMonth) => StatementPeriod(
        DateTime(aMonth.year, aMonth.month),
        DateTime(aMonth.year, aMonth.month + 1),
      );

  factory StatementPeriod.days(DateTime aFirst, DateTime aLast) => StatementPeriod(
        DateTime(aFirst.year, aFirst.month, aFirst.day),
        DateTime(aLast.year, aLast.month, aLast.day + 1),
      );

  DateTime get lastDay => DateTime(to.year, to.month, to.day - 1);

  bool get isValid => to.isAfter(from) && lastDay.difference(from).inDays < maxStatementDays;

  String get fileName => 'statement_${_wire(from)}_${_wire(lastDay)}.xlsx';

  static String _wire(DateTime aDay) => DateFormat('yyyy-MM-dd').format(aDay);
}

List<DateTime> statementMonths(DateTime aNow) =>
    [for (var index = 0; index < _monthChoices; index++) DateTime(aNow.year, aNow.month - index)];

Map<String, String> statementLabels() => {
      for (final key in statementLabelKeys) key: 'statement.xlsx.$key'.tr(),
      for (final category in TxCategory.values) 'cat.${category.name}': 'finance.cat.${category.name}'.tr(),
      for (final unit in ItemUnit.values) 'unit.${unit.wire}': 'items.unit_short_${unit.wire}'.tr(),
    };

Future<void> showStatementDialog(BuildContext aContext, {required WalletScope aScope, DateTime? aFrom, DateTime? aTo})
{
  return showDialog<void>(
    context: aContext,
    builder: (_) => StatementDialog(scope: aScope, from: aFrom, to: aTo),
  );
}

class StatementDialog extends ConsumerStatefulWidget
{
  final WalletScope scope;
  final DateTime? from;
  final DateTime? to;

  const StatementDialog({super.key, required this.scope, this.from, this.to});

  @override
  ConsumerState<StatementDialog> createState() => _StatementDialogState();
}

class _StatementDialogState extends ConsumerState<StatementDialog>
{
  late final List<DateTime> _months = statementMonths(DateTime.now());
  late StatementMode _mode = widget.from == null ? StatementMode.month : StatementMode.custom;
  late DateTime _month = _months.first;
  late DateTime _first = widget.from ?? DateTime(DateTime.now().year, DateTime.now().month);
  late DateTime _last = _initialLast();
  late WalletScope _scope = widget.scope;
  bool _isBusy = false;

  DateTime _initialLast()
  {
    final to = widget.to;
    final today = DateTime.now();
    if (to == null)
    {
      return DateTime(today.year, today.month, today.day);
    }
    final last = DateTime(to.year, to.month, to.day - (to.hour == 0 && to.minute == 0 ? 1 : 0));
    return last.isAfter(today) ? DateTime(today.year, today.month, today.day) : last;
  }

  WalletScope _listedScope()
  {
    final wallets = ref.read(walletsProv).valueOrNull ?? const <AccountDto>[];
    final items = walletScopeItems(wallets, ref.read(sessionUserIdProv));
    return items.any((aItem) => aItem.value == _scope.value) ? _scope : const WalletScope(null);
  }

  StatementPeriod get _period => _mode == StatementMode.month ? StatementPeriod.month(_month) : StatementPeriod.days(_first, _last);

  Future<void> _pickRange() async
  {
    final today = DateTime.now();
    final picked = await showDateRangePicker(
      context: context,
      firstDate: DateTime(2000),
      lastDate: DateTime(today.year, today.month, today.day),
      initialDateRange: DateTimeRange(start: _first, end: _last.isBefore(_first) ? _first : _last),
    );
    if (picked != null && mounted)
    {
      setState(()
      {
        _first = picked.start;
        _last = picked.end;
      });
    }
  }

  Future<void> _download() async
  {
    final period = _period;
    final scope = _listedScope();
    if (!period.isValid)
    {
      return;
    }
    setState(() => _isBusy = true);
    try
    {
      final bytes = await ref.read(apiProv).downloadStatement(
            aFrom: period.from,
            aTo: period.to,
            aAccountId: scope.accountId,
            aOwnerId: scope.ownerId,
            aLabels: statementLabels(),
          );
      await ref.read(fileSaverProv)(bytes, period.fileName, xlsxMime);
      if (!mounted)
      {
        return;
      }
      showInfoSnack(context, 'statement.ready'.tr(args: [period.fileName]));
      Navigator.of(context).pop();
    }
    catch (aError)
    {
      if (mounted)
      {
        showErrorSnack(context, aError);
      }
    }
    finally
    {
      if (mounted)
      {
        setState(() => _isBusy = false);
      }
    }
  }

  @override
  Widget build(BuildContext aContext)
  {
    final locale = aContext.locale.toLanguageTag();
    final walletsAsync = ref.watch(walletsProv);
    final scopeItems = walletScopeItems(walletsAsync.valueOrNull ?? const <AccountDto>[], ref.watch(sessionUserIdProv));
    final isScopeListed = scopeItems.any((aItem) => aItem.value == _scope.value);
    final period = _period;
    final dayFormat = DateFormat.yMMMd(locale);

    return AlertDialog(
      title: Text('statement.title'.tr()),
      content: SizedBox(
        width: 420,
        child: SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text('statement.hint'.tr(), style: TextStyle(color: aContext.palette.inkSecondary)),
              const SizedBox(height: 16),
              SegmentedButton<StatementMode>(
                key: const ValueKey('statement.mode'),
                showSelectedIcon: false,
                segments: [
                  ButtonSegment(value: StatementMode.month, label: Text('statement.mode_month'.tr())),
                  ButtonSegment(value: StatementMode.custom, label: Text('statement.mode_custom'.tr())),
                ],
                selected: {_mode},
                onSelectionChanged: _isBusy ? null : (aValue) => setState(() => _mode = aValue.first),
              ),
              const SizedBox(height: 16),
              if (_mode == StatementMode.month)
                DropdownButtonFormField<DateTime>(
                  key: const ValueKey('statement.month'),
                  initialValue: _month,
                  isExpanded: true,
                  decoration: InputDecoration(
                    labelText: 'statement.month'.tr(),
                    border: const OutlineInputBorder(),
                    isDense: true,
                  ),
                  items: [
                    for (final month in _months)
                      DropdownMenuItem(value: month, child: Text(toBeginningOfSentenceCase(DateFormat.yMMMM(locale).format(month)))),
                  ],
                  onChanged: _isBusy ? null : (aValue) => setState(() => _month = aValue ?? _month),
                )
              else
                OutlinedButton.icon(
                  key: const ValueKey('statement.range'),
                  onPressed: _isBusy ? null : _pickRange,
                  icon: const Icon(AppIcons.calendarRange, size: 18),
                  label: Text('${dayFormat.format(period.from)} – ${dayFormat.format(period.lastDay)}'),
                ),
              if (!period.isValid) ...[
                const SizedBox(height: 6),
                Text(
                  'statement.too_long'.tr(args: ['$maxStatementDays']),
                  style: TextStyle(fontSize: 12, color: aContext.palette.danger),
                ),
              ],
              const SizedBox(height: 16),
              if (walletsAsync.isLoading && !isScopeListed)
                const LinearProgressIndicator()
              else
                DropdownButtonFormField<String?>(
                  key: ValueKey('statement.wallet.$isScopeListed'),
                  initialValue: isScopeListed ? _scope.value : null,
                  isExpanded: true,
                  decoration: InputDecoration(
                    labelText: 'finance.wallet'.tr(),
                    border: const OutlineInputBorder(),
                    isDense: true,
                  ),
                  items: scopeItems,
                  onChanged: _isBusy ? null : (aValue) => setState(() => _scope = WalletScope(aValue)),
                ),
            ],
          ),
        ),
      ),
      actions: [
        TextButton(
          onPressed: _isBusy ? null : () => Navigator.of(aContext).pop(),
          child: Text('common.cancel'.tr()),
        ),
        FilledButton.icon(
          key: const ValueKey('statement.download'),
          onPressed: _isBusy || !period.isValid ? null : _download,
          icon: _isBusy
              ? const SizedBox(width: 16, height: 16, child: CircularProgressIndicator(strokeWidth: 2))
              : const Icon(AppIcons.download, size: 18),
          label: Text('statement.download'.tr()),
        ),
      ],
    );
  }
}
