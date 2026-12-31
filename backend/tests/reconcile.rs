mod common;

use std::io::Cursor;
use std::str::FromStr;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use backend::banking::reconcile::reconcile;
use backend::banking::sync::sync_connection;
use calamine::{open_workbook_from_rs, Data, Range, Reader, Xlsx};
use chrono::{Duration, Utc};
use common::bank_mocks::{mono_item, spawn_mono, MONO_TOKEN};
use common::{bank_config, TestApp, TestUser};
use http_body_util::BodyExt;
use rust_decimal::Decimal;
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

async fn send(
    a_app: &TestApp,
    a_user: &TestUser,
    a_method: Method,
    a_uri: &str,
    a_body: Option<Value>,
) -> (StatusCode, Value)
{
    let reply = a_app.call(a_method, a_uri, Some(&a_user.token), a_body).await;
    (reply.status, reply.body)
}

async fn wallet(a_app: &TestApp, a_user: &TestUser, a_name: &str, a_curr: &str, a_type: &str) -> Uuid
{
    let curr_id = a_app.currency_by_code(&a_user.token, a_curr).await;
    let (status, wallet) = send(
        a_app,
        a_user,
        Method::POST,
        "/api/wallets",
        Some(json!({ "name": a_name, "curr_id": curr_id, "account_type": a_type })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{wallet}");
    wallet["id"].as_str().unwrap().parse().unwrap()
}

async fn item(a_app: &TestApp, a_user: &TestUser) -> String
{
    let (status, item) = send(
        a_app,
        a_user,
        Method::POST,
        "/api/dicts/items",
        Some(json!({ "name": "Покупка", "kind": "product", "unit": "piece" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{item}");
    item["id"].as_str().unwrap().to_string()
}

async fn receipt_body(
    a_app: &TestApp,
    a_user: &TestUser,
    a_cash: Uuid,
    a_item: &str,
    a_store: &str,
    a_amount: &str,
    a_hours_ago: i64,
) -> Value
{
    let uah = a_app.currency_by_code(&a_user.token, "UAH").await;
    json!({
        "receipt_ts": Utc::now() - Duration::hours(a_hours_ago), "merchant_name": a_store, "curr_id": uah,
        "cash_account_id": a_cash, "is_stocked": false,
        "items": [{ "item_id": a_item, "amount": a_amount }]
    })
}

async fn receipt(a_app: &TestApp, a_user: &TestUser, a_body: Value) -> String
{
    let (status, receipt) = send(a_app, a_user, Method::POST, "/api/receipts", Some(a_body)).await;
    assert_eq!(status, StatusCode::CREATED, "{receipt}");
    receipt["id"].as_str().unwrap().to_string()
}

async fn txs(a_app: &TestApp, a_user: &TestUser) -> Vec<Value>
{
    let (status, page) = send(a_app, a_user, Method::GET, "/api/transactions?limit=200", None).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    page["items"].as_array().unwrap().clone()
}

fn amounts(a_txs: &[Value], a_account: Uuid) -> Vec<String>
{
    let mut amounts: Vec<String> = a_txs
        .iter()
        .filter(|tx| tx["account_id"] == a_account.to_string())
        .map(|tx| tx["amount"].as_str().unwrap().to_string())
        .collect();
    amounts.sort();
    amounts
}

struct Bank<'a>
{
    amount: &'a str,
    hours_ago: i64,
    description: &'a str,
    category: &'a str,
    op: Option<(&'a str, &'a str)>,
}

impl<'a> Bank<'a>
{
    fn new(a_amount: &'a str, a_hours_ago: i64, a_description: &'a str) -> Self
    {
        Self {
            amount: a_amount,
            hours_ago: a_hours_ago,
            description: a_description,
            category: "other",
            op: None,
        }
    }
}

async fn bank_tx(a_db: &PgPool, a_account: Uuid, a_tx: Bank<'_>) -> Uuid
{
    sqlx::query_scalar(
        r#"
        INSERT INTO transactions (
            user_id, account_id, curr_id, amount, tx_type, tx_ts, ext_id, source, description, category,
            op_amount, op_curr_id, rule_key
        )
        SELECT a.user_id, a.id, a.curr_id, $2,
               CASE WHEN $2 > 0 THEN 'income'::tx_type_t ELSE 'expense'::tx_type_t END,
               $3, gen_random_uuid()::text, 'bank', $4, $5::tx_cat_t, $6,
               (SELECT id FROM currencies WHERE code = $7), ''
        FROM accounts a WHERE a.id = $1
        RETURNING id
        "#,
    )
    .bind(a_account)
    .bind(Decimal::from_str(a_tx.amount).unwrap())
    .bind(Utc::now() - Duration::hours(a_tx.hours_ago))
    .bind(a_tx.description)
    .bind(a_tx.category)
    .bind(a_tx.op.map(|(amount, _)| Decimal::from_str(amount).unwrap()))
    .bind(a_tx.op.map(|(_, code)| code))
    .fetch_one(a_db)
    .await
    .unwrap()
}

fn find(a_txs: &[Value], a_id: Uuid) -> Value
{
    a_txs.iter().find(|tx| tx["id"] == a_id.to_string()).cloned().unwrap()
}

async fn totals(a_app: &TestApp, a_user: &TestUser) -> (String, String)
{
    let from = (Utc::now() - Duration::days(30)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let to = (Utc::now() + Duration::hours(1)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let (status, stats) = send(
        a_app,
        a_user,
        Method::GET,
        &format!("/api/stats/cashflow?bucket=day&from={from}&to={to}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{stats}");
    let cashflow = &stats["series"][0];
    let (status, categories) = send(
        a_app,
        a_user,
        Method::GET,
        &format!("/api/stats/categories?from={from}&to={to}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{categories}");
    assert_eq!(categories["series"][0]["expense_total"], cashflow["expense_total"]);
    assert_eq!(categories["series"][0]["income_total"], cashflow["income_total"]);
    (
        cashflow["income_total"].as_str().unwrap().to_string(),
        cashflow["expense_total"].as_str().unwrap().to_string(),
    )
}

async fn statement_sheets(a_app: &TestApp, a_user: &TestUser) -> (Range<Data>, Range<Data>)
{
    let body = json!({ "from": Utc::now() - Duration::days(30), "to": Utc::now() + Duration::hours(1) });
    let request = Request::builder()
        .method(Method::POST)
        .uri("/api/finance/statement")
        .header(header::AUTHORIZATION, format!("Bearer {}", a_user.token))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = a_app.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = response.into_body().collect().await.unwrap().to_bytes().to_vec();
    let mut workbook: Xlsx<_> = open_workbook_from_rs(Cursor::new(bytes)).unwrap();
    (
        workbook.worksheet_range("Statement").unwrap(),
        workbook.worksheet_range("Totals").unwrap(),
    )
}

fn rows_with(a_sheet: &Range<Data>, a_column: usize, a_value: &str) -> Vec<Vec<String>>
{
    a_sheet
        .rows()
        .filter(|row| row.get(a_column).is_some_and(|cell| *cell == a_value))
        .map(|row| row.iter().map(|cell| cell.to_string()).collect())
        .collect()
}

#[sqlx::test(migrations = "./migrations")]
async fn imported_card_payments_replace_cash_receipts_and_cancellations_leave_totals(a_db: PgPool)
{
    let history = vec![
        mono_item("silpo", 29 * 60, -5000, 5411, "Сільпо"),
        mono_item("post", 20 * 60, -12000, 4215, "Нова Пошта"),
        mono_item("post-back", 19 * 60, 12000, 4215, "Скасування. Нова Пошта"),
        mono_item("coffee", 6 * 24 * 60, -350, 5814, "Кава"),
    ];
    let (mono_url, _mono) = spawn_mono(history).await;
    let app = TestApp::with_banks(a_db.clone(), bank_config(&mono_url));
    let alice = app.user("alice@example.com").await;
    let pocket = wallet(&app, &alice, "На кармане", "UAH", "cash").await;
    let goods = item(&app, &alice).await;
    let silpo_body = receipt_body(&app, &alice, pocket, &goods, "Сільпо", "50", 30).await;
    let silpo = receipt(&app, &alice, silpo_body.clone()).await;
    let market = receipt_body(&app, &alice, pocket, &goods, "Рынок", "20", 30).await;
    receipt(&app, &alice, market).await;
    let coffee = receipt_body(&app, &alice, pocket, &goods, "Кава", "3.50", 30).await;
    receipt(&app, &alice, coffee).await;

    let connected = app
        .call(
            Method::POST,
            "/api/banks/monobank",
            Some(&alice.token),
            Some(json!({ "token": MONO_TOKEN })),
        )
        .await;
    assert_eq!(connected.status, StatusCode::CREATED, "{}", connected.body);
    let conn_id: Uuid = connected.body["id"].as_str().unwrap().parse().unwrap();
    sync_connection(&app.state, conn_id).await;

    let list = txs(&app, &alice).await;
    assert_eq!(amounts(&list, pocket), vec!["-20.00", "-3.50"]);
    let paid = list
        .iter()
        .find(|tx| tx["description"] == "Сільпо" && tx["source"] == "bank")
        .unwrap();
    assert_eq!(paid["receipt_id"], silpo.as_str());
    let cancelled: Vec<&Value> = list.iter().filter(|tx| tx["is_cancelled"] == true).collect();
    assert_eq!(cancelled.len(), 2);
    assert_eq!(totals(&app, &alice).await, ("0.00".to_string(), "77.00".to_string()));
    let (_, linked) = send(&app, &alice, Method::GET, &format!("/api/receipts/{silpo}"), None).await;
    assert_eq!(linked["paid_total"], "50.00");
    assert_eq!(linked["cash_amount"], "0.00");

    let (status, unlinked) = send(
        &app,
        &alice,
        Method::PUT,
        &format!("/api/receipts/{silpo}"),
        Some(silpo_body),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{unlinked}");
    assert_eq!(unlinked["cash_amount"], "50.00");
    reconcile(&a_db, alice.id).await.unwrap();
    let list = txs(&app, &alice).await;
    assert_eq!(amounts(&list, pocket), vec!["-20.00", "-3.50", "-50.00"]);
    assert_eq!(totals(&app, &alice).await.1, "127.00");
}

#[sqlx::test(migrations = "./migrations")]
async fn matching_respects_the_window_currency_category_and_late_cancellations(a_db: PgPool)
{
    let app = TestApp::new(a_db.clone());
    let alice = app.user("alice@example.com").await;
    let pocket = wallet(&app, &alice, "На кармане", "UAH", "cash").await;
    let card = wallet(&app, &alice, "Карта", "UAH", "card").await;
    let euro = wallet(&app, &alice, "Евро", "EUR", "card").await;
    let goods = item(&app, &alice).await;
    for (store, amount) in [
        ("Аптека", "80"),
        ("Окно", "11"),
        ("Мимо", "12"),
        ("Отель", "400"),
        ("Банкомат", "200"),
    ]
    {
        let body = receipt_body(&app, &alice, pocket, &goods, store, amount, 100).await;
        receipt(&app, &alice, body).await;
    }
    let pharmacy = bank_tx(&a_db, card, Bank::new("-80", 90, "Аптека")).await;
    let inside = bank_tx(&a_db, card, Bank::new("-11", 100 - 71, "Окно")).await;
    let outside = bank_tx(&a_db, card, Bank::new("-12", 100 - 74, "Мимо")).await;
    let foreign = bank_tx(
        &a_db,
        euro,
        Bank {
            op: Some(("-400", "UAH")),
            ..Bank::new("-9.50", 99, "HOTEL")
        },
    )
    .await;
    let atm = bank_tx(
        &a_db,
        card,
        Bank {
            category: "cash",
            ..Bank::new("-200", 99, "Банкомат")
        },
    )
    .await;
    reconcile(&a_db, alice.id).await.unwrap();

    let list = txs(&app, &alice).await;
    assert_eq!(amounts(&list, pocket), vec!["-12.00", "-200.00"]);
    for id in [pharmacy, inside, foreign]
    {
        assert!(find(&list, id)["receipt_id"].is_string(), "{}", find(&list, id));
    }
    for id in [outside, atm]
    {
        assert!(find(&list, id)["receipt_id"].is_null(), "{}", find(&list, id));
    }

    bank_tx(&a_db, card, Bank::new("80", 89, "Скасування. Аптека")).await;
    reconcile(&a_db, alice.id).await.unwrap();
    let list = txs(&app, &alice).await;
    assert_eq!(find(&list, pharmacy)["is_cancelled"], true);
    assert!(find(&list, pharmacy)["receipt_id"].is_null());
    assert_eq!(amounts(&list, pocket), vec!["-12.00", "-200.00", "-80.00"]);

    let retry = bank_tx(&a_db, card, Bank::new("-80", 88, "Аптека")).await;
    let lonely = bank_tx(&a_db, card, Bank::new("15", 10, "Скасування. Ничего")).await;
    reconcile(&a_db, alice.id).await.unwrap();
    let list = txs(&app, &alice).await;
    assert!(find(&list, retry)["receipt_id"].is_string());
    assert_eq!(find(&list, lonely)["is_cancelled"], false);
    assert_eq!(amounts(&list, pocket), vec!["-12.00", "-200.00"]);

    let (statement, totals) = statement_sheets(&app, &alice).await;
    assert_eq!(rows_with(&statement, 2, "Cancelled expense").len(), 1);
    assert_eq!(rows_with(&statement, 2, "Cancellation").len(), 1);
    let card_totals = &rows_with(&totals, 0, "Карта")[0];
    assert_eq!((card_totals[2].as_str(), card_totals[3].as_str()), ("15", "303"));
}
