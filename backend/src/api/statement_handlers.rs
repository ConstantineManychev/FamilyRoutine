use std::collections::HashMap;

use axum::extract::State;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use chrono::{Duration, Utc};
use chrono_tz::Tz;
use rust_decimal::Decimal;
use shared_schema::StatementRequest;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::api::extract::{ApiJson, AuthUser};
use crate::domain::errors::ApiError;
use crate::services::planner::parse_zone;
use crate::services::statement::{
    build_statement, is_date_format, Labels, Statement, StatementItem, StatementReceipt, StatementTx, DATE_FORMAT_KEYS,
    MAX_LABELS, MAX_LABEL_KEY_LEN, MAX_LABEL_LEN,
};
use crate::state::AppState;

const MAX_PERIOD_DAYS: i64 = 400;
const MAX_TXS: usize = 20_000;
const XLSX_MIME: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

fn clean_labels(a_labels: HashMap<String, String>) -> Result<HashMap<String, String>, ApiError>
{
    if a_labels.len() > MAX_LABELS
    {
        return Err(ApiError::Validation("labels"));
    }
    a_labels
        .into_iter()
        .map(|(key, value)| {
            let value = value.trim().to_string();
            let is_key_valid = !key.is_empty()
                && key.len() <= MAX_LABEL_KEY_LEN
                && key
                    .chars()
                    .all(|value| value.is_ascii_lowercase() || value.is_ascii_digit() || value == '_' || value == '.');
            let is_value_valid = value.chars().count() <= MAX_LABEL_LEN && !value.chars().any(char::is_control);
            let is_format_valid = !DATE_FORMAT_KEYS.contains(&key.as_str()) || is_date_format(&value);
            if is_key_valid && is_value_valid && is_format_valid
            {
                Ok((key, value))
            }
            else
            {
                Err(ApiError::Validation("labels"))
            }
        })
        .collect()
}

async fn statement_zone(a_conn: &mut PgConnection, a_user_id: Uuid, a_tz: Option<&str>) -> Result<Tz, ApiError>
{
    if let Some(name) = a_tz
    {
        return parse_zone(name).ok_or(ApiError::Validation("tz"));
    }
    let stored = sqlx::query_scalar!("SELECT tz FROM notify_settings WHERE user_id = $1", a_user_id)
        .fetch_optional(&mut *a_conn)
        .await?;
    Ok(stored.as_deref().and_then(parse_zone).unwrap_or(Tz::UTC))
}

async fn scope_name(
    a_conn: &mut PgConnection,
    a_user_id: Uuid,
    a_account_id: Option<Uuid>,
    a_owner_id: Option<Uuid>,
) -> Result<Option<String>, ApiError>
{
    if let Some(account_id) = a_account_id
    {
        let name = sqlx::query_scalar!(
            r#"
            SELECT a.name
            FROM accounts a
            JOIN account_viewers v ON v.account_id = a.id AND v.viewer_id = $2
            WHERE a.id = $1
            "#,
            account_id,
            a_user_id
        )
        .fetch_optional(&mut *a_conn)
        .await?
        .ok_or(ApiError::NotFound)?;
        return Ok(Some(name));
    }
    let Some(owner_id) = a_owner_id
    else
    {
        return Ok(None);
    };
    let name = sqlx::query_scalar!(
        r#"
        SELECT u.first_name || ' ' || u.last_name AS "name!"
        FROM users u
        WHERE u.id = $1
          AND (u.id = $2 OR EXISTS (
              SELECT 1 FROM accounts a
              JOIN account_viewers v ON v.account_id = a.id AND v.viewer_id = $2
              WHERE a.user_id = u.id
          ))
        "#,
        owner_id,
        a_user_id
    )
    .fetch_optional(&mut *a_conn)
    .await?
    .ok_or(ApiError::NotFound)?;
    Ok(Some(name))
}

async fn load_receipts(
    a_conn: &mut PgConnection,
    a_user_id: Uuid,
    a_zone: Tz,
    a_ids: &[Uuid],
) -> Result<HashMap<Uuid, StatementReceipt>, ApiError>
{
    let heads = sqlx::query!(
        r#"
        SELECT r.id, r.receipt_ts, c.code AS curr_code, r.discount,
               COALESCE(
                   r.merchant_name,
                   m.name,
                   CASE WHEN can_see_scoped(p.owner_id, p.family_id, $2) THEN p.name END
               ) AS store
        FROM receipts r
        JOIN currencies c ON c.id = r.curr_id
        LEFT JOIN merchants m ON m.id = r.merchant_id
        LEFT JOIN places p ON p.id = r.place_id
        WHERE r.id = ANY($1)
        "#,
        a_ids,
        a_user_id
    )
    .fetch_all(&mut *a_conn)
    .await?;
    let mut receipts: HashMap<Uuid, StatementReceipt> = heads
        .into_iter()
        .map(|head| {
            (
                head.id,
                StatementReceipt {
                    ts: head.receipt_ts.with_timezone(&a_zone).naive_local(),
                    store: head.store,
                    curr_code: head.curr_code,
                    discount: head.discount,
                    items: Vec::new(),
                },
            )
        })
        .collect();

    let items = sqlx::query!(
        r#"
        SELECT ri.receipt_id, i.name, i.barcode, ri.qty, i.unit::text AS "unit!", ri.unit_price, ri.amount
        FROM receipt_items ri
        JOIN items i ON i.id = ri.item_id
        WHERE ri.receipt_id = ANY($1)
        ORDER BY ri.receipt_id, ri.pos
        "#,
        a_ids
    )
    .fetch_all(&mut *a_conn)
    .await?;
    for item in items
    {
        if let Some(receipt) = receipts.get_mut(&item.receipt_id)
        {
            receipt.items.push(StatementItem {
                name: item.name,
                barcode: item.barcode,
                qty: item.qty.normalize(),
                unit: item.unit,
                unit_price: item.unit_price,
                amount: item.amount,
            });
        }
    }
    Ok(receipts)
}

pub async fn finance_statement(
    State(a_state): State<AppState>,
    a_user: AuthUser,
    ApiJson(a_req): ApiJson<StatementRequest>,
) -> Result<Response, ApiError>
{
    if a_req.to <= a_req.from
    {
        return Err(ApiError::Validation("to"));
    }
    if a_req.to - a_req.from > Duration::days(MAX_PERIOD_DAYS)
    {
        return Err(ApiError::Validation("from"));
    }
    let labels = Labels::new(clean_labels(a_req.labels)?);

    let mut conn = a_state.db.acquire().await?;
    let zone = statement_zone(&mut conn, a_user.user_id, a_req.tz.as_deref()).await?;
    let scope = scope_name(&mut conn, a_user.user_id, a_req.account_id, a_req.owner_id).await?;

    let rows = sqlx::query!(
        r#"
        SELECT
            t.tx_ts,
            a.name AS wallet,
            CASE WHEN a.user_id IS DISTINCT FROM $1 THEN owner.first_name || ' ' || owner.last_name END AS owner_name,
            c.code AS curr_code,
            t.amount,
            t.op_amount,
            oc.code AS "op_curr_code?",
            t.category::text AS category,
            COALESCE(r.merchant_name, rm.name, m.name, NULLIF(t.counterparty, '')) AS title,
            t.description,
            t.note,
            t.is_pending,
            t.transfer_id,
            t.receipt_id,
            t.reversal_id IS NOT NULL AS "is_cancelled!",
            peer.wallet AS "peer_wallet?",
            peer.amount AS "peer_amount?",
            peer.curr_code AS "peer_curr_code?"
        FROM transactions t
        JOIN account_viewers v ON v.account_id = t.account_id AND v.viewer_id = $1
        JOIN accounts a ON a.id = t.account_id
        LEFT JOIN users owner ON owner.id = a.user_id
        JOIN currencies c ON c.id = t.curr_id
        LEFT JOIN currencies oc ON oc.id = t.op_curr_id
        LEFT JOIN merchants m ON m.id = t.merchant_id
        LEFT JOIN receipts r ON r.id = t.receipt_id
        LEFT JOIN merchants rm ON rm.id = r.merchant_id
        LEFT JOIN LATERAL (
            SELECT pa.name AS wallet, p.amount, pc.code AS curr_code
            FROM transactions p
            JOIN account_viewers pv ON pv.account_id = p.account_id AND pv.viewer_id = $1
            JOIN accounts pa ON pa.id = p.account_id
            JOIN currencies pc ON pc.id = p.curr_id
            WHERE t.transfer_id IS NOT NULL AND p.transfer_id = t.transfer_id AND p.id <> t.id
            LIMIT 1
        ) peer ON TRUE
        WHERE t.tx_ts >= $2 AND t.tx_ts < $3
          AND ($4::uuid IS NULL OR t.account_id = $4)
          AND ($5::uuid IS NULL OR a.user_id = $5)
        ORDER BY t.tx_ts, t.amount, t.id
        LIMIT $6
        "#,
        a_user.user_id,
        a_req.from,
        a_req.to,
        a_req.account_id,
        a_req.owner_id,
        (MAX_TXS + 1) as i64
    )
    .fetch_all(&mut *conn)
    .await?;
    if rows.len() > MAX_TXS
    {
        return Err(ApiError::Conflict("STATEMENT_TOO_BIG"));
    }

    let mut receipt_ids: Vec<Uuid> = rows.iter().filter_map(|row| row.receipt_id).collect();
    receipt_ids.sort_unstable();
    receipt_ids.dedup();
    let receipts = load_receipts(&mut conn, a_user.user_id, zone, &receipt_ids).await?;

    let txs = rows
        .into_iter()
        .map(|row| {
            let wallet = match row.owner_name
            {
                Some(owner) => format!("{} ({owner})", row.wallet),
                None => row.wallet,
            };
            let description = row.description.filter(|value| !value.trim().is_empty());
            let title = row.title.or_else(|| description.clone());
            let note = row
                .note
                .or_else(|| description.filter(|value| Some(value) != title.as_ref()));
            StatementTx {
                ts: row.tx_ts.with_timezone(&zone).naive_local(),
                wallet,
                curr_code: row.curr_code,
                amount: row.amount,
                op_amount: row.op_amount,
                op_curr_code: row.op_curr_code,
                category: row.category,
                title,
                note,
                is_pending: row.is_pending,
                is_cancelled: row.is_cancelled,
                transfer_id: row.transfer_id,
                peer_wallet: row.peer_wallet,
                peer_amount: row.peer_amount.map(|amount: Decimal| amount.abs()),
                peer_curr_code: row.peer_curr_code,
                receipt_id: row.receipt_id,
            }
        })
        .collect();

    let from = a_req.from.with_timezone(&zone).date_naive();
    let to = (a_req.to - Duration::seconds(1)).with_timezone(&zone).date_naive();
    let statement = Statement {
        from,
        to,
        scope,
        generated: Utc::now().with_timezone(&zone).naive_local(),
        txs,
        receipts,
    };
    let bytes = build_statement(&statement, &labels).map_err(ApiError::internal)?;
    let disposition = format!("attachment; filename=\"statement_{from}_{to}.xlsx\"");
    Ok((
        [
            (header::CONTENT_TYPE, XLSX_MIME.to_string()),
            (header::CONTENT_DISPOSITION, disposition),
        ],
        bytes,
    )
        .into_response())
}
