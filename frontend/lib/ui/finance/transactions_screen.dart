import 'dart:async';

import 'package:easy_localization/easy_localization.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../domain/models.dart';
import '../../providers/api_prov.dart';
import '../common/app_icons.dart';
import '../common/feedback.dart';
import '../common/money.dart';
import '../common/page_frames.dart';
import 'finance_dialogs.dart';
import 'finance_settings.dart';
import 'statement_dialog.dart';
import 'wallet_scope.dart';
import '../common/app_theme.dart';

class TransactionsScreen extends ConsumerStatefulWidget
{
  final TxCategory? initialCategory;
  final bool isUncategorized;
  final DateTime? initialFrom;
  final DateTime? initialTo;
  final String? initialAccountId;
  final String? initialOwnerId;

  const TransactionsScreen({
    super.key,
    this.initialCategory,
    this.isUncategorized = false,
    this.initialFrom,
    this.initialTo,
    this.initialAccountId,
    this.initialOwnerId,
  });

  factory TransactionsScreen.fromQuery(Map<String, String> aQuery, {Key? aKey}) => TransactionsScreen(
        key: aKey,
        initialCategory: TxCategory.parse(aQuery['category']),
        isUncategorized: aQuery['uncategorized'] == 'true',
        initialFrom: DateTime.tryParse(aQuery['from'] ?? '')?.toLocal(),
        initialTo: DateTime.tryParse(aQuery['to'] ?? '')?.toLocal(),
        initialAccountId: aQuery['account_id'],
        initialOwnerId: aQuery['owner_id'],
      );

  @override
  ConsumerState<TransactionsScreen> createState() => _TransactionsScreenState();
}

class _TransactionsScreenState extends ConsumerState<TransactionsScreen>
{
  String _query = '';
  Timer? _debounce;
  List<TxDto> _items = const [];
  String? _cursor;
  late WalletScope _scope = WalletScope.of(aAccountId: widget.initialAccountId, aOwnerId: widget.initialOwnerId);
  late TxCategory? _category = widget.initialCategory;
  late bool _isUncategorized = widget.isUncategorized && widget.initialCategory == null;
  late DateTime? _from = widget.initialFrom;
  late DateTime? _to = widget.initialTo;
  Object? _loadError;
  bool _isLoading = false;
  String? _convertTo;
  List<String> _missingRates = const [];

  static const String _uncategorizedValue = 'none';

  @override
  void initState()
  {
    super.initState();
    _init();
  }

  Future<void> _init() async
  {
    _convertTo = await loadConvertTo();
    if (mounted)
    {
      await _reload();
    }
  }

  void _openSettings(List<AccountDto> aWallets)
  {
    showConvertSheet(
      context,
      aConvertTo: _convertTo,
      aWallets: aWallets,
      aOnChanged: (aCode)
      {
        setState(() => _convertTo = aCode);
        storeConvertTo(aCode);
        _reload();
      },
    );
  }

  @override
  void dispose()
  {
    _debounce?.cancel();
    super.dispose();
  }

  Future<void> _reload() => _load(aIsReset: true);

  Future<void> _load({bool aIsReset = false}) async
  {
    setState(()
    {
      _isLoading = true;
      _loadError = null;
    });

    try
    {
      final page = await ref.read(apiProv).getTransactions(
            aAccountId: _scope.accountId,
            aOwnerId: _scope.ownerId,
            aCursor: aIsReset ? null : _cursor,
            aQuery: _query,
            aCategory: _category,
            aIsUncategorized: _isUncategorized,
            aFrom: _from,
            aTo: _to,
            aConvertTo: _convertTo,
          );

      if (!mounted)
      {
        return;
      }

      setState(()
      {
        _items = aIsReset ? page.items : [..._items, ...page.items];
        _cursor = page.nextCursor;
        _missingRates = page.missingRates;
      });
    }
    catch (aError)
    {
      if (mounted)
      {
        setState(() => _loadError = aError);
      }
    }
    finally
    {
      if (mounted)
      {
        setState(() => _isLoading = false);
      }
    }
  }

  void _onSearchChanged(String aQuery)
  {
    _query = aQuery;
    _debounce?.cancel();
    _debounce = Timer(const Duration(milliseconds: 400), _reload);
  }

  Future<void> _openDialog(Widget aDialog) async
  {
    final isChanged = await showDialog<bool>(context: context, builder: (_) => aDialog);
    if (isChanged == true)
    {
      ref.invalidate(walletsProv);
      await _reload();
    }
  }

  @override
  Widget build(BuildContext aContext)
  {
    aContext.locale;
    final wallets = ref.watch(walletsProv).valueOrNull ?? const <AccountDto>[];

    final padding = screenPadding(aContext);

    return ListPage(
      title: 'finance.transactions'.tr(),
      onAdd: () => _openDialog(const CashEntryDialog(isIncome: true)),
      addTooltip: 'finance.cash_entry'.tr(),
      onSearch: _onSearchChanged,
      actions: [
        IconButton(
          tooltip: 'finance.to_cash'.tr(),
          icon: const Icon(AppIcons.arrowLeftRight),
          onPressed: () => _openDialog(const TransferDialog()),
        ),
        IconButton(
          key: const ValueKey('transactions.statement'),
          tooltip: 'statement.title'.tr(),
          icon: const Icon(AppIcons.fileSpreadsheet),
          onPressed: () => showStatementDialog(aContext, aScope: _scope, aFrom: _from, aTo: _to),
        ),
        IconButton(
          key: const ValueKey('transactions.settings'),
          tooltip: 'finance.list_settings'.tr(),
          icon: Icon(AppIcons.settings, color: _convertTo == null ? null : aContext.colors.primary),
          onPressed: () => _openSettings(wallets),
        ),
      ],
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: EdgeInsets.fromLTRB(padding.left, 8, padding.right, 0),
            child: Wrap(
              spacing: 12,
              runSpacing: 12,
              children: [
                SizedBox(
                  width: 260,
                  child: DropdownButtonFormField<String?>(
                    initialValue: _scope.value,
                    isExpanded: true,
                    decoration: InputDecoration(
                      labelText: 'finance.wallet'.tr(),
                      border: const OutlineInputBorder(),
                      isDense: true,
                    ),
                    items: walletScopeItems(wallets, ref.watch(sessionUserIdProv)),
                    onChanged: (aValue)
                    {
                      setState(() => _scope = WalletScope(aValue));
                      _reload();
                    },
                  ),
                ),
                SizedBox(
                  width: 220,
                  child: DropdownButtonFormField<String?>(
                    initialValue: _isUncategorized ? _uncategorizedValue : _category?.name,
                    isExpanded: true,
                    decoration: InputDecoration(
                      labelText: 'finance.category'.tr(),
                      border: const OutlineInputBorder(),
                      isDense: true,
                    ),
                    items: [
                      DropdownMenuItem<String?>(value: null, child: Text('finance.all_categories'.tr())),
                      ...TxCategory.values.map((aCategory) => DropdownMenuItem<String?>(
                            value: aCategory.name,
                            child: Row(children: [
                              Icon(categoryIcon(aCategory), size: 16),
                              const SizedBox(width: 8),
                              Flexible(child: Text(categoryLabel(aCategory), overflow: TextOverflow.ellipsis)),
                            ]),
                          )),
                      DropdownMenuItem<String?>(value: _uncategorizedValue, child: Text(categoryLabel(null))),
                    ],
                    onChanged: (aValue)
                    {
                      setState(()
                      {
                        _isUncategorized = aValue == _uncategorizedValue;
                        _category = TxCategory.parse(aValue);
                      });
                      _reload();
                    },
                  ),
                ),
                if (_convertTo != null)
                  InputChip(
                    key: const ValueKey('transactions.convert_chip'),
                    avatar: const Icon(AppIcons.arrowLeftRight, size: 16),
                    label: Text('finance.convert_short'.tr(args: [_convertTo!])),
                    onPressed: () => _openSettings(wallets),
                    onDeleted: ()
                    {
                      setState(() => _convertTo = null);
                      storeConvertTo(null);
                      _reload();
                    },
                  ),
                if (_from != null || _to != null)
                  InputChip(
                    avatar: const Icon(AppIcons.calendar, size: 16),
                    label: Text(_periodLabel(aContext)),
                    onDeleted: ()
                    {
                      setState(()
                      {
                        _from = null;
                        _to = null;
                      });
                      _reload();
                    },
                  ),
              ],
            ),
          ),
          if (_missingRates.isNotEmpty)
            Padding(
              padding: EdgeInsets.fromLTRB(padding.left, 8, padding.right, 0),
              child: Text(
                'finance.missing_rates'.tr(args: [_missingRates.join(', ')]),
                style: TextStyle(fontSize: 12, color: aContext.palette.warning),
              ),
            ),
          const SizedBox(height: 8),
          Expanded(child: _buildList(aContext)),
        ],
      ),
    );
  }

  String _periodLabel(BuildContext aContext)
  {
    final from = _from;
    final to = _to;
    final first = from == null ? '…' : formatDate(aContext, from);
    final last = to == null ? '…' : formatDate(aContext, to.subtract(const Duration(minutes: 1)));
    return '$first — $last';
  }

  Widget _buildList(BuildContext aContext)
  {
    if (_loadError != null && _items.isEmpty)
    {
      return ErrorRetry(error: _loadError!, onRetry: _reload);
    }

    if (_items.isEmpty)
    {
      return _isLoading
          ? const Center(child: CircularProgressIndicator())
          : Center(child: Text('finance.no_transactions'.tr(), style: TextStyle(color: context.palette.inkMuted)));
    }

    final rows = <Widget>[];
    DateTime? currentDay;

    for (final tx in _items)
    {
      final day = DateTime(tx.txTs.year, tx.txTs.month, tx.txTs.day);
      if (day != currentDay)
      {
        currentDay = day;
        rows.add(Padding(
          padding: const EdgeInsets.only(top: 16, bottom: 6, left: 4),
          child: Text(
            formatDay(aContext, day),
            style: TextStyle(color: context.palette.inkSecondary, fontWeight: FontWeight.w600),
          ),
        ));
      }
      rows.add(TxTile(tx: tx, onTap: () => _openDialog(TxDetailDialog(tx: tx))));
    }

    if (_cursor != null)
    {
      rows.add(Padding(
        padding: const EdgeInsets.symmetric(vertical: 16),
        child: Center(
          child: OutlinedButton(
            onPressed: _isLoading ? null : _load,
            child: Text('finance.load_more'.tr()),
          ),
        ),
      ));
    }

    final padding = screenPadding(aContext);
    return RefreshIndicator(
      onRefresh: _reload,
      child: ListView(key: const PageStorageKey('list.transactions'), padding: padding.copyWith(top: 0), children: rows),
    );
  }
}

class TxTile extends StatelessWidget
{
  final TxDto tx;
  final VoidCallback? onTap;
  final Widget? trailing;
  final bool isFlat;

  const TxTile({super.key, required this.tx, this.onTap, this.trailing, this.isFlat = false});

  @override
  Widget build(BuildContext aContext)
  {
    final subtitle = [
      tx.accountOwnerName == null ? tx.accountName : '${tx.accountName} · ${tx.accountOwnerName!.split(' ').first}',
      DateFormat.Hm(aContext.locale.toLanguageTag()).format(tx.txTs),
      if (tx.isTransfer)
        tx.peerAccountName == null ? 'finance.transfer'.tr() : 'finance.transfer_with'.tr(args: [tx.peerAccountName!])
      else
        categoryLabel(tx.category),
      if (tx.isPending) 'finance.pending'.tr(),
      if (tx.isCancelled) 'finance.cancelled'.tr(),
      if (tx.balanceDocId != null) 'balance.tx_marker'.tr(),
    ].join(' · ');

    final amountColor = tx.isTransfer || tx.isCancelled
        ? aContext.palette.inkMuted
        : tx.amount > 0
            ? aContext.palette.positive
            : aContext.palette.inkPrimary;

    final tile = ListTile(
      onTap: onTap,
      leading: CircleAvatar(
        backgroundColor: aContext.palette.surfaceMuted,
        child: Icon(tx.isTransfer ? AppIcons.arrowLeftRight : categoryIcon(tx.category), size: 18, color: aContext.palette.inkSecondary),
      ),
      title: Row(
        children: [
          Flexible(child: Text(tx.title, maxLines: 1, overflow: TextOverflow.ellipsis)),
          if (tx.receiptId != null) ...[
            const SizedBox(width: 6),
            Icon(AppIcons.receipt, size: 14, color: aContext.palette.inkMuted),
          ],
        ],
      ),
      subtitle: Text(subtitle, maxLines: 1, overflow: TextOverflow.ellipsis),
      trailing: trailing ??
          (tx.isConverted
              ? Column(
                  mainAxisSize: MainAxisSize.min,
                  mainAxisAlignment: MainAxisAlignment.center,
                  crossAxisAlignment: CrossAxisAlignment.end,
                  children: [
                    Text(
                      formatMoney(aContext, tx.convertedAmount!, tx.convertedCurrCode!, aIsSigned: true),
                      key: ValueKey('tx.converted.${tx.id}'),
                      style: TextStyle(fontSize: 15, fontWeight: FontWeight.w600, color: amountColor),
                    ),
                    Text(
                      formatMoney(aContext, tx.amount, tx.currCode, aIsSigned: true),
                      style: TextStyle(fontSize: 12, color: aContext.palette.inkMuted),
                    ),
                  ],
                )
              : Text(
                  formatMoney(aContext, tx.amount, tx.currCode, aIsSigned: true),
                  style: TextStyle(
                    fontSize: 15,
                    fontWeight: FontWeight.w600,
                    color: amountColor,
                    decoration: tx.isCancelled ? TextDecoration.lineThrough : null,
                  ),
                )),
    );

    if (isFlat)
    {
      return tile;
    }

    return Card(
      margin: const EdgeInsets.only(bottom: 6),
      elevation: 0,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(10),
        side: BorderSide(color: aContext.palette.border),
      ),
      child: tile,
    );
  }
}
