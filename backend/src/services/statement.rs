use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{NaiveDate, NaiveDateTime};
use rust_decimal::Decimal;
use rust_xlsxwriter::{Color, Format, FormatAlign, FormatBorder, Workbook, Worksheet, XlsxError};
use uuid::Uuid;

pub const MAX_LABELS: usize = 150;
pub const MAX_LABEL_KEY_LEN: usize = 40;
pub const MAX_LABEL_LEN: usize = 120;
pub const MAX_DATE_FORMAT_LEN: usize = 24;
pub const DATE_FORMAT_KEYS: [&str; 2] = ["date_format", "day_format"];
const MAX_SHEET_NAME_LEN: usize = 31;
const HEADER_ROW: u32 = 5;
const A4_PAPER: u8 = 9;
const MONEY_FORMAT: &str = "#,##0.00";
const QTY_FORMAT: &str = "#,##0.###";
const MUTED_COLOR: u32 = 0x5B6B7F;
const HEADER_COLOR: u32 = 0xE8EDF3;

const DEFAULT_LABELS: &[(&str, &str)] = &[
    ("sheet_statement", "Statement"),
    ("sheet_transfers", "Transfers"),
    ("sheet_purchases", "Purchases"),
    ("sheet_totals", "Totals"),
    ("title", "Statement"),
    ("transfers_title", "Transfers between wallets"),
    ("purchases_title", "Purchases from receipts"),
    ("totals_title", "Totals"),
    ("period", "Period"),
    ("wallets", "Wallets"),
    ("all_wallets", "All wallets"),
    ("generated", "Generated"),
    ("col_date", "Date"),
    ("col_wallet", "Wallet"),
    ("col_type", "Type"),
    ("col_category", "Category"),
    ("col_description", "Description / item"),
    ("col_income", "Income"),
    ("col_expense", "Expense"),
    ("col_currency", "Currency"),
    ("col_op_amount", "Original amount"),
    ("col_peer", "Transfer"),
    ("col_note", "Note"),
    ("col_barcode", "Barcode"),
    ("col_qty", "Qty"),
    ("col_unit", "Unit"),
    ("col_price", "Price"),
    ("col_item_sum", "Item sum"),
    ("col_from", "From"),
    ("col_to", "To"),
    ("col_debited", "Debited"),
    ("col_credited", "Credited"),
    ("col_store", "Store"),
    ("col_item", "Item"),
    ("col_transfers_in", "Transfers in"),
    ("col_transfers_out", "Transfers out"),
    ("col_change", "Change"),
    ("type_income", "Income"),
    ("type_expense", "Expense"),
    ("type_transfer_in", "Transfer in"),
    ("type_transfer_out", "Transfer out"),
    ("type_cancelled_expense", "Cancelled expense"),
    ("type_cancellation", "Cancellation"),
    ("pending", "pending"),
    ("discount", "Discount"),
    ("receipt_total", "Receipt total"),
    ("by_wallet", "By wallet"),
    ("by_category", "By category"),
    ("total", "Total"),
    ("no_category", "No category"),
    ("cat.groceries", "Groceries"),
    ("cat.restaurants", "Cafes and restaurants"),
    ("cat.transport", "Transport"),
    ("cat.fuel", "Fuel"),
    ("cat.shopping", "Shopping"),
    ("cat.health", "Health"),
    ("cat.utilities", "Utilities"),
    ("cat.entertainment", "Entertainment"),
    ("cat.travel", "Travel"),
    ("cat.education", "Education"),
    ("cat.home", "Home"),
    ("cat.cash", "Cash"),
    ("cat.transfer", "Transfers"),
    ("cat.fees", "Fees"),
    ("cat.income", "Income"),
    ("cat.other", "Other"),
    ("unit.piece", "pcs"),
    ("unit.kilogram", "kg"),
    ("unit.liter", "l"),
    ("unit.meter", "m"),
    ("unit.square_meter", "m²"),
    ("unit.hour", "h"),
    ("date_format", "yyyy-mm-dd hh:mm"),
    ("day_format", "yyyy-mm-dd"),
];

pub fn is_date_format(a_value: &str) -> bool
{
    !a_value.is_empty()
        && a_value.chars().count() <= MAX_DATE_FORMAT_LEN
        && a_value.chars().all(|value| "dmyhsDMYHS .:/-,".contains(value))
}

pub struct Labels
{
    custom: HashMap<String, String>,
}

impl Labels
{
    pub fn new(a_custom: HashMap<String, String>) -> Self
    {
        Self { custom: a_custom }
    }

    pub fn get(&self, a_key: &str) -> &str
    {
        self.custom
            .get(a_key)
            .map(String::as_str)
            .or_else(|| {
                DEFAULT_LABELS
                    .iter()
                    .find(|(key, _)| *key == a_key)
                    .map(|(_, value)| *value)
            })
            .unwrap_or_default()
    }

    fn coded(&self, a_prefix: &str, a_code: &str) -> String
    {
        let label = self.get(&format!("{a_prefix}.{a_code}"));
        if label.is_empty()
        {
            a_code.to_string()
        }
        else
        {
            label.to_string()
        }
    }

    fn category(&self, a_code: Option<&str>) -> String
    {
        a_code.map_or_else(|| self.get("no_category").to_string(), |code| self.coded("cat", code))
    }
}

pub struct StatementTx
{
    pub ts: NaiveDateTime,
    pub wallet: String,
    pub curr_code: String,
    pub amount: Decimal,
    pub op_amount: Option<Decimal>,
    pub op_curr_code: Option<String>,
    pub category: Option<String>,
    pub title: Option<String>,
    pub note: Option<String>,
    pub is_pending: bool,
    pub is_cancelled: bool,
    pub transfer_id: Option<Uuid>,
    pub peer_wallet: Option<String>,
    pub peer_amount: Option<Decimal>,
    pub peer_curr_code: Option<String>,
    pub receipt_id: Option<Uuid>,
}

impl StatementTx
{
    fn is_income(&self) -> bool
    {
        self.amount > Decimal::ZERO
    }
}

pub struct StatementItem
{
    pub name: String,
    pub barcode: Option<String>,
    pub qty: Decimal,
    pub unit: String,
    pub unit_price: Option<Decimal>,
    pub amount: Decimal,
}

pub struct StatementReceipt
{
    pub ts: NaiveDateTime,
    pub store: Option<String>,
    pub curr_code: String,
    pub discount: Decimal,
    pub items: Vec<StatementItem>,
}

impl StatementReceipt
{
    fn total(&self) -> Decimal
    {
        self.items.iter().map(|item| item.amount).sum::<Decimal>() - self.discount
    }
}

pub struct Statement
{
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub scope: Option<String>,
    pub generated: NaiveDateTime,
    pub txs: Vec<StatementTx>,
    pub receipts: HashMap<Uuid, StatementReceipt>,
}

struct RowStyle
{
    text: Format,
    money: Format,
    date: Format,
}

struct Formats
{
    title: Format,
    header: Format,
    bold: Format,
    bold_money: Format,
    day: Format,
    date: Format,
    money: Format,
    qty: Format,
    text: Format,
    transfer: RowStyle,
    item: RowStyle,
    item_qty: Format,
}

impl Formats
{
    fn new(a_labels: &Labels) -> Self
    {
        let date_format = a_labels.get("date_format");
        let day_format = a_labels.get("day_format");
        let muted = |a_format: Format| a_format.set_font_color(Color::RGB(MUTED_COLOR));
        Self {
            title: Format::new().set_bold().set_font_size(14),
            header: Format::new()
                .set_bold()
                .set_text_wrap()
                .set_background_color(Color::RGB(HEADER_COLOR))
                .set_border_bottom(FormatBorder::Thin),
            bold: Format::new().set_bold(),
            bold_money: Format::new().set_bold().set_num_format(MONEY_FORMAT),
            day: Format::new().set_num_format(day_format).set_align(FormatAlign::Left),
            date: Format::new().set_num_format(date_format).set_align(FormatAlign::Left),
            money: Format::new().set_num_format(MONEY_FORMAT),
            qty: Format::new().set_num_format(QTY_FORMAT),
            text: Format::new(),
            transfer: RowStyle {
                text: muted(Format::new().set_italic()),
                money: muted(Format::new().set_italic().set_num_format(MONEY_FORMAT)),
                date: muted(
                    Format::new()
                        .set_italic()
                        .set_num_format(date_format)
                        .set_align(FormatAlign::Left),
                ),
            },
            item: RowStyle {
                text: muted(Format::new().set_indent(2)),
                money: muted(Format::new().set_num_format(MONEY_FORMAT)),
                date: muted(Format::new().set_num_format(date_format)),
            },
            item_qty: muted(Format::new().set_num_format(QTY_FORMAT)),
        }
    }
}

fn sheet_name(a_labels: &Labels, a_key: &str, a_taken: &mut HashSet<String>) -> String
{
    let fallback = DEFAULT_LABELS
        .iter()
        .find(|(key, _)| *key == a_key)
        .map(|(_, value)| *value)
        .unwrap_or("Sheet");
    let cleaned: String = a_labels
        .get(a_key)
        .chars()
        .filter(|value| !"[]:*?/\\'".contains(*value) && !value.is_control())
        .take(MAX_SHEET_NAME_LEN)
        .collect();
    let base = if cleaned.trim().is_empty()
    {
        fallback.to_string()
    }
    else
    {
        cleaned.trim().to_string()
    };
    let mut name = base.clone();
    let mut index = 2;
    while !a_taken.insert(name.to_lowercase())
    {
        let suffix = format!(" {index}");
        name = format!(
            "{}{suffix}",
            base.chars().take(MAX_SHEET_NAME_LEN - suffix.len()).collect::<String>()
        );
        index += 1;
    }
    name
}

fn write_head(
    a_sheet: &mut Worksheet,
    a_statement: &Statement,
    a_labels: &Labels,
    a_formats: &Formats,
    a_title_key: &str,
) -> Result<(), XlsxError>
{
    a_sheet.write_with_format(0, 0, a_labels.get(a_title_key), &a_formats.title)?;
    a_sheet.write_with_format(1, 0, a_labels.get("period"), &a_formats.bold)?;
    a_sheet.write_with_format(1, 1, &a_statement.from, &a_formats.day)?;
    a_sheet.write_with_format(1, 2, &a_statement.to, &a_formats.day)?;
    a_sheet.write_with_format(2, 0, a_labels.get("wallets"), &a_formats.bold)?;
    let scope = a_statement
        .scope
        .clone()
        .unwrap_or_else(|| a_labels.get("all_wallets").to_string());
    a_sheet.write(2, 1, scope)?;
    a_sheet.write_with_format(3, 0, a_labels.get("generated"), &a_formats.bold)?;
    a_sheet.write_with_format(3, 1, &a_statement.generated, &a_formats.date)?;
    Ok(())
}

fn write_header_row(
    a_sheet: &mut Worksheet,
    a_labels: &Labels,
    a_formats: &Formats,
    a_columns: &[(&str, f64)],
) -> Result<(), XlsxError>
{
    for (index, (key, width)) in a_columns.iter().enumerate()
    {
        let column = index as u16;
        a_sheet.write_with_format(HEADER_ROW, column, a_labels.get(key), &a_formats.header)?;
        a_sheet.set_column_width(column, *width)?;
    }
    a_sheet.set_freeze_panes(HEADER_ROW + 1, 0)?;
    a_sheet
        .set_paper_size(A4_PAPER)
        .set_landscape()
        .set_print_fit_to_pages(1, 0)
        .set_repeat_rows(HEADER_ROW, HEADER_ROW)?;
    Ok(())
}

fn tx_type(a_tx: &StatementTx, a_labels: &Labels) -> String
{
    if a_tx.is_cancelled
    {
        let key = if a_tx.is_income()
        {
            "type_cancellation"
        }
        else
        {
            "type_cancelled_expense"
        };
        return a_labels.get(key).to_string();
    }
    let key = match (a_tx.transfer_id.is_some(), a_tx.is_income())
    {
        (true, true) => "type_transfer_in",
        (true, false) => "type_transfer_out",
        (false, true) => "type_income",
        (false, false) => "type_expense",
    };
    if a_tx.is_pending
    {
        format!("{} ({})", a_labels.get(key), a_labels.get("pending"))
    }
    else
    {
        a_labels.get(key).to_string()
    }
}

fn peer_text(a_tx: &StatementTx) -> Option<String>
{
    a_tx.transfer_id?;
    let peer = a_tx.peer_wallet.as_deref()?;
    Some(
        if a_tx.is_income()
        {
            format!("← {peer}")
        }
        else
        {
            format!("→ {peer}")
        },
    )
}

fn op_text(a_tx: &StatementTx) -> Option<String>
{
    let code = a_tx.op_curr_code.as_deref()?;
    if code == a_tx.curr_code
    {
        return None;
    }
    Some(format!("{} {code}", a_tx.op_amount?.abs().round_dp(2)))
}

fn write_text(
    a_sheet: &mut Worksheet,
    a_row: u32,
    a_column: u16,
    a_value: Option<&str>,
    a_format: &Format,
) -> Result<(), XlsxError>
{
    match a_value.filter(|value| !value.is_empty())
    {
        Some(value) => a_sheet.write_string_with_format(a_row, a_column, value, a_format)?,
        None => a_sheet.write_blank(a_row, a_column, a_format)?,
    };
    Ok(())
}

fn write_statement_sheet(
    a_sheet: &mut Worksheet,
    a_statement: &Statement,
    a_labels: &Labels,
    a_formats: &Formats,
) -> Result<(), XlsxError>
{
    write_head(a_sheet, a_statement, a_labels, a_formats, "title")?;
    write_header_row(
        a_sheet,
        a_labels,
        a_formats,
        &[
            ("col_date", 17.0),
            ("col_wallet", 20.0),
            ("col_type", 16.0),
            ("col_category", 18.0),
            ("col_description", 40.0),
            ("col_income", 13.0),
            ("col_expense", 13.0),
            ("col_currency", 9.0),
            ("col_op_amount", 15.0),
            ("col_peer", 20.0),
            ("col_note", 30.0),
            ("col_barcode", 16.0),
            ("col_qty", 9.0),
            ("col_unit", 7.0),
            ("col_price", 12.0),
            ("col_item_sum", 13.0),
        ],
    )?;
    a_sheet.group_symbols_above(true);

    let mut row = HEADER_ROW + 1;
    let mut shown: HashSet<Uuid> = HashSet::new();
    for tx in &a_statement.txs
    {
        let (text, money, date) = if tx.transfer_id.is_some() || tx.is_cancelled
        {
            (
                &a_formats.transfer.text,
                &a_formats.transfer.money,
                &a_formats.transfer.date,
            )
        }
        else
        {
            (&a_formats.text, &a_formats.money, &a_formats.date)
        };
        a_sheet.write_with_format(row, 0, &tx.ts, date)?;
        write_text(a_sheet, row, 1, Some(&tx.wallet), text)?;
        write_text(a_sheet, row, 2, Some(&tx_type(tx, a_labels)), text)?;
        write_text(a_sheet, row, 3, Some(&a_labels.category(tx.category.as_deref())), text)?;
        write_text(a_sheet, row, 4, tx.title.as_deref(), text)?;
        let column = if tx.is_income() { 5 } else { 6 };
        a_sheet.write_with_format(row, column, tx.amount.abs(), money)?;
        write_text(a_sheet, row, 7, Some(&tx.curr_code), text)?;
        write_text(a_sheet, row, 8, op_text(tx).as_deref(), text)?;
        write_text(a_sheet, row, 9, peer_text(tx).as_deref(), text)?;
        write_text(a_sheet, row, 10, tx.note.as_deref(), text)?;
        row += 1;

        let Some(receipt) = tx
            .receipt_id
            .filter(|id| shown.insert(*id))
            .and_then(|id| a_statement.receipts.get(&id))
        else
        {
            continue;
        };
        let first = row;
        for item in &receipt.items
        {
            write_text(a_sheet, row, 4, Some(&item.name), &a_formats.item.text)?;
            write_text(a_sheet, row, 7, Some(&receipt.curr_code), &a_formats.item.text)?;
            write_text(a_sheet, row, 11, item.barcode.as_deref(), &a_formats.item.text)?;
            a_sheet.write_with_format(row, 12, item.qty, &a_formats.item_qty)?;
            write_text(
                a_sheet,
                row,
                13,
                Some(&a_labels.coded("unit", &item.unit)),
                &a_formats.item.text,
            )?;
            if let Some(price) = item.unit_price
            {
                a_sheet.write_with_format(row, 14, price, &a_formats.item.money)?;
            }
            a_sheet.write_with_format(row, 15, item.amount, &a_formats.item.money)?;
            row += 1;
        }
        if receipt.discount > Decimal::ZERO
        {
            write_text(a_sheet, row, 4, Some(a_labels.get("discount")), &a_formats.item.text)?;
            a_sheet.write_with_format(row, 15, -receipt.discount, &a_formats.item.money)?;
            row += 1;
        }
        write_text(a_sheet, row, 4, Some(a_labels.get("receipt_total")), &a_formats.bold)?;
        a_sheet.write_with_format(row, 15, receipt.total(), &a_formats.bold_money)?;
        a_sheet.group_rows(first, row)?;
        row += 1;
    }
    if row > HEADER_ROW + 1
    {
        a_sheet.autofilter(HEADER_ROW, 0, row - 1, 15)?;
    }
    Ok(())
}

fn write_transfers_sheet(
    a_sheet: &mut Worksheet,
    a_statement: &Statement,
    a_labels: &Labels,
    a_formats: &Formats,
) -> Result<(), XlsxError>
{
    write_head(a_sheet, a_statement, a_labels, a_formats, "transfers_title")?;
    write_header_row(
        a_sheet,
        a_labels,
        a_formats,
        &[
            ("col_date", 17.0),
            ("col_from", 22.0),
            ("col_debited", 13.0),
            ("col_currency", 9.0),
            ("col_to", 22.0),
            ("col_credited", 13.0),
            ("col_currency", 9.0),
            ("col_note", 30.0),
        ],
    )?;
    let mut row = HEADER_ROW + 1;
    let mut seen: HashSet<Uuid> = HashSet::new();
    for tx in &a_statement.txs
    {
        let Some(transfer_id) = tx.transfer_id
        else
        {
            continue;
        };
        if !seen.insert(transfer_id)
        {
            continue;
        }
        let own = (
            Some(tx.wallet.as_str()),
            Some(tx.amount.abs()),
            Some(tx.curr_code.as_str()),
        );
        let peer = (
            tx.peer_wallet.as_deref(),
            tx.peer_amount.map(|amount| amount.abs()),
            tx.peer_curr_code.as_deref(),
        );
        let (from, to) = if tx.is_income() { (peer, own) } else { (own, peer) };
        a_sheet.write_with_format(row, 0, &tx.ts, &a_formats.date)?;
        write_text(a_sheet, row, 1, from.0, &a_formats.text)?;
        if let Some(amount) = from.1
        {
            a_sheet.write_with_format(row, 2, amount, &a_formats.money)?;
        }
        write_text(a_sheet, row, 3, from.2, &a_formats.text)?;
        write_text(a_sheet, row, 4, to.0, &a_formats.text)?;
        if let Some(amount) = to.1
        {
            a_sheet.write_with_format(row, 5, amount, &a_formats.money)?;
        }
        write_text(a_sheet, row, 6, to.2, &a_formats.text)?;
        write_text(a_sheet, row, 7, tx.note.as_deref(), &a_formats.text)?;
        row += 1;
    }
    if row > HEADER_ROW + 1
    {
        a_sheet.autofilter(HEADER_ROW, 0, row - 1, 7)?;
    }
    Ok(())
}

fn write_purchases_sheet(
    a_sheet: &mut Worksheet,
    a_statement: &Statement,
    a_labels: &Labels,
    a_formats: &Formats,
) -> Result<(), XlsxError>
{
    write_head(a_sheet, a_statement, a_labels, a_formats, "purchases_title")?;
    write_header_row(
        a_sheet,
        a_labels,
        a_formats,
        &[
            ("col_date", 17.0),
            ("col_store", 22.0),
            ("col_item", 40.0),
            ("col_barcode", 16.0),
            ("col_qty", 9.0),
            ("col_unit", 7.0),
            ("col_price", 12.0),
            ("col_item_sum", 13.0),
            ("col_currency", 9.0),
            ("col_wallet", 20.0),
        ],
    )?;
    let mut row = HEADER_ROW + 1;
    let mut seen: HashSet<Uuid> = HashSet::new();
    for tx in &a_statement.txs
    {
        let Some(receipt) = tx
            .receipt_id
            .filter(|id| seen.insert(*id))
            .and_then(|id| a_statement.receipts.get(&id))
        else
        {
            continue;
        };
        let lines = receipt
            .items
            .iter()
            .map(|item| (item.name.as_str(), item.barcode.as_deref(), Some(item), item.amount))
            .chain(
                (receipt.discount > Decimal::ZERO).then(|| (a_labels.get("discount"), None, None, -receipt.discount)),
            );
        for (name, barcode, item, amount) in lines
        {
            a_sheet.write_with_format(row, 0, &receipt.ts, &a_formats.date)?;
            write_text(a_sheet, row, 1, receipt.store.as_deref(), &a_formats.text)?;
            write_text(a_sheet, row, 2, Some(name), &a_formats.text)?;
            write_text(a_sheet, row, 3, barcode, &a_formats.text)?;
            if let Some(item) = item
            {
                a_sheet.write_with_format(row, 4, item.qty, &a_formats.qty)?;
                write_text(
                    a_sheet,
                    row,
                    5,
                    Some(&a_labels.coded("unit", &item.unit)),
                    &a_formats.text,
                )?;
                if let Some(price) = item.unit_price
                {
                    a_sheet.write_with_format(row, 6, price, &a_formats.money)?;
                }
            }
            a_sheet.write_with_format(row, 7, amount, &a_formats.money)?;
            write_text(a_sheet, row, 8, Some(&receipt.curr_code), &a_formats.text)?;
            write_text(a_sheet, row, 9, Some(&tx.wallet), &a_formats.text)?;
            row += 1;
        }
    }
    if row > HEADER_ROW + 1
    {
        a_sheet.autofilter(HEADER_ROW, 0, row - 1, 9)?;
    }
    Ok(())
}

#[derive(Default)]
struct WalletSums
{
    income: Decimal,
    expense: Decimal,
    transfers_in: Decimal,
    transfers_out: Decimal,
}

impl WalletSums
{
    fn add(&mut self, a_tx: &StatementTx)
    {
        let amount = a_tx.amount.abs();
        match (a_tx.transfer_id.is_some(), a_tx.is_income())
        {
            (true, true) => self.transfers_in += amount,
            (true, false) => self.transfers_out += amount,
            (false, true) => self.income += amount,
            (false, false) => self.expense += amount,
        }
    }

    fn merge(&mut self, a_other: &WalletSums)
    {
        self.income += a_other.income;
        self.expense += a_other.expense;
        self.transfers_in += a_other.transfers_in;
        self.transfers_out += a_other.transfers_out;
    }

    fn values(&self) -> [Decimal; 5]
    {
        [
            self.income,
            self.expense,
            self.transfers_in,
            self.transfers_out,
            self.income - self.expense + self.transfers_in - self.transfers_out,
        ]
    }
}

fn write_totals_sheet(
    a_sheet: &mut Worksheet,
    a_statement: &Statement,
    a_labels: &Labels,
    a_formats: &Formats,
) -> Result<(), XlsxError>
{
    write_head(a_sheet, a_statement, a_labels, a_formats, "totals_title")?;
    a_sheet.write_with_format(HEADER_ROW - 1, 0, a_labels.get("by_wallet"), &a_formats.bold)?;
    write_header_row(
        a_sheet,
        a_labels,
        a_formats,
        &[
            ("col_wallet", 24.0),
            ("col_currency", 17.0),
            ("col_income", 14.0),
            ("col_expense", 14.0),
            ("col_transfers_in", 14.0),
            ("col_transfers_out", 14.0),
            ("col_change", 14.0),
        ],
    )?;
    let mut wallets: BTreeMap<(String, String), WalletSums> = BTreeMap::new();
    let mut categories: BTreeMap<(String, String), (Decimal, Decimal)> = BTreeMap::new();
    for tx in a_statement.txs.iter().filter(|tx| !tx.is_cancelled)
    {
        wallets
            .entry((tx.wallet.clone(), tx.curr_code.clone()))
            .or_default()
            .add(tx);
        if tx.transfer_id.is_none()
        {
            let sums = categories
                .entry((a_labels.category(tx.category.as_deref()), tx.curr_code.clone()))
                .or_default();
            if tx.is_income()
            {
                sums.1 += tx.amount;
            }
            else
            {
                sums.0 -= tx.amount;
            }
        }
    }

    let mut row = HEADER_ROW + 1;
    let mut by_currency: BTreeMap<String, WalletSums> = BTreeMap::new();
    for ((wallet, currency), sums) in &wallets
    {
        write_text(a_sheet, row, 0, Some(wallet), &a_formats.text)?;
        write_text(a_sheet, row, 1, Some(currency), &a_formats.text)?;
        for (offset, value) in sums.values().into_iter().enumerate()
        {
            a_sheet.write_with_format(row, 2 + offset as u16, value, &a_formats.money)?;
        }
        by_currency.entry(currency.clone()).or_default().merge(sums);
        row += 1;
    }
    for (currency, sums) in &by_currency
    {
        write_text(a_sheet, row, 0, Some(a_labels.get("total")), &a_formats.bold)?;
        write_text(a_sheet, row, 1, Some(currency), &a_formats.bold)?;
        for (offset, value) in sums.values().into_iter().enumerate()
        {
            a_sheet.write_with_format(row, 2 + offset as u16, value, &a_formats.bold_money)?;
        }
        row += 1;
    }

    row += 1;
    a_sheet.write_with_format(row, 0, a_labels.get("by_category"), &a_formats.bold)?;
    row += 1;
    for (column, key) in ["col_category", "col_currency", "col_expense", "col_income"]
        .iter()
        .enumerate()
    {
        a_sheet.write_with_format(row, column as u16, a_labels.get(key), &a_formats.header)?;
    }
    row += 1;
    for ((category, currency), (expense, income)) in &categories
    {
        write_text(a_sheet, row, 0, Some(category), &a_formats.text)?;
        write_text(a_sheet, row, 1, Some(currency), &a_formats.text)?;
        a_sheet.write_with_format(row, 2, *expense, &a_formats.money)?;
        a_sheet.write_with_format(row, 3, *income, &a_formats.money)?;
        row += 1;
    }
    Ok(())
}

pub fn build_statement(a_statement: &Statement, a_labels: &Labels) -> Result<Vec<u8>, XlsxError>
{
    let formats = Formats::new(a_labels);
    let mut taken = HashSet::new();
    let mut workbook = Workbook::new();

    let sheet = workbook.add_worksheet();
    sheet.set_name(sheet_name(a_labels, "sheet_statement", &mut taken))?;
    write_statement_sheet(sheet, a_statement, a_labels, &formats)?;

    let sheet = workbook.add_worksheet();
    sheet.set_name(sheet_name(a_labels, "sheet_transfers", &mut taken))?;
    write_transfers_sheet(sheet, a_statement, a_labels, &formats)?;

    let sheet = workbook.add_worksheet();
    sheet.set_name(sheet_name(a_labels, "sheet_purchases", &mut taken))?;
    write_purchases_sheet(sheet, a_statement, a_labels, &formats)?;

    let sheet = workbook.add_worksheet();
    sheet.set_name(sheet_name(a_labels, "sheet_totals", &mut taken))?;
    write_totals_sheet(sheet, a_statement, a_labels, &formats)?;

    workbook.save_to_buffer()
}

#[cfg(test)]
mod tests
{
    use super::*;

    #[test]
    fn date_formats_allow_only_date_parts()
    {
        assert!(is_date_format("dd.mm.yyyy hh:mm"));
        assert!(is_date_format("yyyy/mm/dd"));
        assert!(!is_date_format("0.00"));
        assert!(!is_date_format("[Red]dd"));
        assert!(!is_date_format(""));
    }

    #[test]
    fn labels_fall_back_to_english_and_codes()
    {
        let labels = Labels::new(HashMap::from([("cat.fuel".to_string(), "Топливо".to_string())]));
        assert_eq!(labels.category(Some("fuel")), "Топливо");
        assert_eq!(labels.category(Some("health")), "Health");
        assert_eq!(labels.category(Some("unknown")), "unknown");
        assert_eq!(labels.category(None), "No category");
    }

    #[test]
    fn sheet_names_are_cleaned_and_unique()
    {
        let labels = Labels::new(HashMap::from([
            ("sheet_statement".to_string(), "Итоги: [ноябрь]".to_string()),
            ("sheet_totals".to_string(), "итоги ноябрь".to_string()),
        ]));
        let mut taken = HashSet::new();
        assert_eq!(sheet_name(&labels, "sheet_statement", &mut taken), "Итоги ноябрь");
        assert_eq!(sheet_name(&labels, "sheet_totals", &mut taken), "итоги ноябрь 2");
        assert_eq!(
            sheet_name(&Labels::new(HashMap::new()), "sheet_purchases", &mut taken),
            "Purchases"
        );
    }
}
