use std::collections::HashSet;

use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::api::place_handlers::learn_merchant_places;
use crate::api::receipt_handlers::resync_receipt_cash;
use crate::banking::matching;
use crate::domain::errors::ApiError;

pub const RECEIPT_MATCH_DAYS: i32 = 3;
pub const REVERSAL_LOOKBACK_DAYS: i32 = 30;
const REVERSAL_PATTERN: &str = "скасування%";

struct Pair
{
    first: Uuid,
    second: Uuid,
}

pub async fn reconcile(a_db: &PgPool, a_user_id: Uuid) -> Result<(), ApiError>
{
    pair_reversals(a_db, a_user_id).await?;
    matching::match_transfers(a_db, a_user_id).await?;
    match_receipts(a_db, a_user_id).await?;
    Ok(())
}

pub async fn reconcile_all(a_db: &PgPool) -> Result<(), ApiError>
{
    let users = sqlx::query_scalar!(
        r#"
        SELECT DISTINCT a.user_id AS "user_id!"
        FROM accounts a
        WHERE a.user_id IS NOT NULL AND EXISTS (SELECT 1 FROM transactions t WHERE t.account_id = a.id)
        "#
    )
    .fetch_all(a_db)
    .await?;

    for user_id in users
    {
        reconcile(a_db, user_id).await?;
    }

    Ok(())
}

async fn lock_user(a_conn: &mut PgConnection, a_user_id: Uuid) -> Result<(), ApiError>
{
    sqlx::query!(
        "SELECT pg_advisory_xact_lock(hashtext($1::text))",
        a_user_id.to_string()
    )
    .execute(&mut *a_conn)
    .await?;
    Ok(())
}

pub async fn pair_reversals(a_db: &PgPool, a_user_id: Uuid) -> Result<usize, ApiError>
{
    let mut tx = a_db.begin().await?;
    lock_user(&mut tx, a_user_id).await?;

    let candidates = sqlx::query_as!(
        Pair,
        r#"
        SELECT e.id AS "first!", r.id AS "second!"
        FROM transactions r
        JOIN accounts a ON a.id = r.account_id AND a.user_id = $1
        JOIN transactions e
          ON e.account_id = r.account_id
         AND e.amount = -r.amount
         AND e.tx_ts BETWEEN r.tx_ts - make_interval(days => $2) AND r.tx_ts
        WHERE r.source = 'bank' AND r.amount > 0 AND r.description ILIKE $3
          AND e.source = 'bank'
          AND r.reversal_id IS NULL AND r.transfer_id IS NULL AND r.receipt_id IS NULL
          AND e.reversal_id IS NULL AND e.transfer_id IS NULL
        ORDER BY
            position(lower(COALESCE(e.description, e.counterparty, '')) IN lower(r.description)) = 0,
            r.tx_ts - e.tx_ts,
            r.tx_ts,
            r.id,
            e.id
        "#,
        a_user_id,
        REVERSAL_LOOKBACK_DAYS,
        REVERSAL_PATTERN
    )
    .fetch_all(&mut *tx)
    .await?;

    let chosen = pick_disjoint(candidates);
    for pair in &chosen
    {
        let receipt_id = sqlx::query_scalar!("SELECT receipt_id FROM transactions WHERE id = $1", pair.first)
            .fetch_one(&mut *tx)
            .await?;
        sqlx::query!(
            r#"
            WITH link AS (SELECT uuid_generate_v4() AS id)
            UPDATE transactions t
            SET reversal_id = link.id, receipt_id = NULL
            FROM link
            WHERE t.id IN ($1, $2)
            "#,
            pair.first,
            pair.second
        )
        .execute(&mut *tx)
        .await?;
        if let Some(receipt_id) = receipt_id
        {
            resync_receipt_cash(&mut tx, receipt_id).await?;
        }
    }

    tx.commit().await?;
    Ok(chosen.len())
}

pub async fn match_receipts(a_db: &PgPool, a_user_id: Uuid) -> Result<usize, ApiError>
{
    let mut tx = a_db.begin().await?;
    lock_user(&mut tx, a_user_id).await?;

    let candidates = sqlx::query_as!(
        Pair,
        r#"
        SELECT c.id AS "first!", t.id AS "second!"
        FROM receipts r
        JOIN transactions c ON c.receipt_id = r.id AND c.source = 'receipt_cash'
        JOIN accounts a ON a.user_id = r.owner_id
        JOIN transactions t ON t.account_id = a.id
        LEFT JOIN merchants rm ON rm.id = r.merchant_id
        WHERE r.owner_id = $1 AND NOT r.is_bank_match_blocked
          AND t.source = 'bank' AND t.amount < 0
          AND t.receipt_id IS NULL AND t.transfer_id IS NULL AND t.reversal_id IS NULL
          AND t.category IS DISTINCT FROM 'cash' AND t.category IS DISTINCT FROM 'transfer'
          AND t.tx_ts BETWEEN r.receipt_ts - make_interval(days => $2) AND r.receipt_ts + make_interval(days => $2)
          AND ((t.curr_id = r.curr_id AND t.amount = c.amount)
               OR (t.curr_id <> r.curr_id AND t.op_curr_id = r.curr_id AND t.op_amount = c.amount))
        ORDER BY
            NOT (
                (r.merchant_id IS NOT NULL AND r.merchant_id IS NOT DISTINCT FROM t.merchant_id)
                OR position(
                    lower(COALESCE(r.merchant_name, rm.name)) IN lower(COALESCE(t.counterparty, t.description, ''))
                ) > 0
            ),
            ABS(EXTRACT(EPOCH FROM t.tx_ts - r.receipt_ts)),
            r.id,
            t.id
        "#,
        a_user_id,
        RECEIPT_MATCH_DAYS
    )
    .fetch_all(&mut *tx)
    .await?;

    let chosen = pick_disjoint(candidates);
    for pair in &chosen
    {
        adopt_cash_payment(&mut tx, a_user_id, pair.first, pair.second).await?;
    }

    tx.commit().await?;
    Ok(chosen.len())
}

async fn adopt_cash_payment(
    a_conn: &mut PgConnection,
    a_user_id: Uuid,
    a_cash_id: Uuid,
    a_bank_id: Uuid,
) -> Result<(), ApiError>
{
    let receipt = sqlx::query!(
        r#"
        SELECT r.id, r.place_id, r.place_addr_id
        FROM transactions c
        JOIN receipts r ON r.id = c.receipt_id
        WHERE c.id = $1
        FOR UPDATE OF r
        "#,
        a_cash_id
    )
    .fetch_one(&mut *a_conn)
    .await?;

    sqlx::query!(
        r#"
        UPDATE transactions t
        SET receipt_id = $3,
            note = COALESCE(t.note, c.note),
            category = CASE WHEN c.is_category_locked THEN c.category ELSE t.category END,
            is_category_locked = t.is_category_locked OR c.is_category_locked
        FROM transactions c
        WHERE t.id = $1 AND c.id = $2
        "#,
        a_bank_id,
        a_cash_id,
        receipt.id
    )
    .execute(&mut *a_conn)
    .await?;

    resync_receipt_cash(a_conn, receipt.id).await?;
    learn_merchant_places(a_conn, a_user_id, receipt.id, receipt.place_id, receipt.place_addr_id).await?;
    Ok(())
}

fn pick_disjoint(a_candidates: Vec<Pair>) -> Vec<Pair>
{
    let mut used: HashSet<Uuid> = HashSet::new();
    a_candidates
        .into_iter()
        .filter(|pair| {
            let is_free = !used.contains(&pair.first) && !used.contains(&pair.second);
            if is_free
            {
                used.insert(pair.first);
                used.insert(pair.second);
            }
            is_free
        })
        .collect()
}

#[cfg(test)]
mod tests
{
    use super::*;

    #[test]
    fn each_side_is_taken_once_in_order_of_preference()
    {
        let pair = |first: u128, second: u128| Pair {
            first: Uuid::from_u128(first),
            second: Uuid::from_u128(second),
        };
        let chosen: Vec<(u128, u128)> = pick_disjoint(vec![pair(1, 10), pair(1, 11), pair(2, 10), pair(2, 11)])
            .into_iter()
            .map(|pair| (pair.first.as_u128(), pair.second.as_u128()))
            .collect();

        assert_eq!(chosen, vec![(1, 10), (2, 11)]);
    }
}
