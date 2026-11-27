mod common;

use std::io::Cursor;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use calamine::{open_workbook_from_rs, Data, Range, Reader, Xlsx};
use chrono::{Duration, Utc};
use common::{TestApp, TestUser};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;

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

async fn download(a_app: &TestApp, a_user: &TestUser, a_body: Value) -> (StatusCode, String, Vec<u8>)
{
    let request = Request::builder()
        .method(Method::POST)
        .uri("/api/finance/statement")
        .header(header::AUTHORIZATION, format!("Bearer {}", a_user.token))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(a_body.to_string()))
        .unwrap();
    let response = a_app.router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let mime = response
        .headers()
        .get(header::CONTENT_TYPE)
        .map(|value| value.to_str().unwrap().to_string())
        .unwrap_or_default();
    let bytes = response.into_body().collect().await.unwrap().to_bytes().to_vec();
    (status, mime, bytes)
}

async fn wallet(a_app: &TestApp, a_user: &TestUser, a_name: &str, a_type: &str, a_curr: &str) -> String
{
    let (status, wallet) = send(
        a_app,
        a_user,
        Method::POST,
        "/api/wallets",
        Some(json!({ "name": a_name, "curr_id": a_curr, "account_type": a_type })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{wallet}");
    wallet["id"].as_str().unwrap().to_string()
}

async fn manual_tx(a_app: &TestApp, a_user: &TestUser, a_wallet: &str, a_amount: &str, a_hours_ago: i64) -> String
{
    let (status, tx) = send(
        a_app,
        a_user,
        Method::POST,
        "/api/transactions",
        Some(json!({ "account_id": a_wallet, "amount": a_amount, "tx_ts": Utc::now() - Duration::hours(a_hours_ago) })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{tx}");
    tx["id"].as_str().unwrap().to_string()
}

async fn item(a_app: &TestApp, a_user: &TestUser, a_name: &str, a_unit: &str, a_barcode: Option<&str>) -> String
{
    let (status, item) = send(
        a_app,
        a_user,
        Method::POST,
        "/api/dicts/items",
        Some(json!({ "name": a_name, "kind": "food", "unit": a_unit, "barcode": a_barcode })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{item}");
    item["id"].as_str().unwrap().to_string()
}

fn sheet(a_bytes: &[u8], a_name: &str) -> Range<Data>
{
    let mut workbook: Xlsx<_> = open_workbook_from_rs(Cursor::new(a_bytes.to_vec())).unwrap();
    workbook.worksheet_range(a_name).unwrap()
}

fn text(a_range: &Range<Data>, a_row: u32, a_column: u32) -> String
{
    a_range
        .get_value((a_row, a_column))
        .map(|value| value.to_string())
        .unwrap_or_default()
}

fn find_row(a_range: &Range<Data>, a_column: u32, a_value: &str) -> u32
{
    (0..a_range.end().map_or(0, |end| end.0 + 1))
        .find(|row| text(a_range, *row, a_column) == a_value)
        .unwrap_or_else(|| panic!("no row with {a_value}"))
}

fn period(a_from_hours: i64, a_to_hours: i64) -> (String, String)
{
    (
        (Utc::now() - Duration::hours(a_from_hours)).to_rfc3339(),
        (Utc::now() + Duration::hours(a_to_hours)).to_rfc3339(),
    )
}

#[sqlx::test(migrations = "./migrations")]
async fn statement_lists_income_expense_transfers_and_receipt_items(a_db: PgPool)
{
    let app = TestApp::new(a_db);
    let alice = app.user("alice@example.com").await;
    let bob = app.user("bob@example.com").await;
    let uah = app.currency_by_code(&alice.token, "UAH").await;
    let card = wallet(&app, &alice, "Карта", "card", &uah).await;
    let cash = wallet(&app, &alice, "Наличные", "cash", &uah).await;
    let bob_card = wallet(&app, &bob, "Карта Боба", "card", &uah).await;

    manual_tx(&app, &alice, &card, "5000", 30).await;
    manual_tx(&app, &bob, &bob_card, "-77", 5).await;
    let (status, transfer) = send(
        &app,
        &alice,
        Method::POST,
        "/api/transfers",
        Some(json!({
            "from_account_id": card, "to_account_id": cash, "amount": "1000", "tx_ts": Utc::now() - Duration::hours(20),
            "note": "На мелкие расходы"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{transfer}");

    let groceries_tx = manual_tx(&app, &alice, &card, "-350", 10).await;
    let milk = item(&app, &alice, "Молоко 2,5%", "liter", Some("4820000000017")).await;
    let bread = item(&app, &alice, "Хлеб", "piece", None).await;
    let (status, receipt) = send(
        &app,
        &alice,
        Method::POST,
        "/api/receipts",
        Some(json!({
            "receipt_ts": Utc::now() - Duration::hours(10), "merchant_name": "Сільпо", "curr_id": uah, "discount": "10",
            "is_stocked": false,
            "items": [
                { "item_id": milk, "qty": "2", "unit_price": "45", "amount": "90" },
                { "item_id": bread, "qty": "1", "unit_price": "270", "amount": "270" }
            ],
            "tx_ids": [groceries_tx]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{receipt}");
    let apples = item(&app, &alice, "Яблоки", "kilogram", Some("2000000000015")).await;
    let (status, market) = send(
        &app,
        &alice,
        Method::POST,
        "/api/receipts",
        Some(json!({
            "receipt_ts": Utc::now() - Duration::hours(2), "merchant_name": "Рынок", "curr_id": uah,
            "cash_account_id": cash, "is_stocked": false,
            "items": [{ "item_id": apples, "qty": "1.5", "unit_price": "40", "amount": "60" }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{market}");
    manual_tx(&app, &alice, &card, "-999", 24 * 40).await;

    let (from, to) = period(48, 1);
    let (status, mime, bytes) = download(
        &app,
        &alice,
        json!({
            "from": from, "to": to, "tz": "Europe/Kyiv",
            "labels": { "sheet_statement": "Выписка", "col_barcode": "Штрихкод", "cat.income": "Доход",
                        "date_format": "dd.mm.yyyy hh:mm", "type_transfer_out": "Перевод: списание" }
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
    assert_eq!(
        mime,
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
    );
    let workbook: Xlsx<_> = open_workbook_from_rs(Cursor::new(bytes.clone())).unwrap();
    assert_eq!(
        workbook.sheet_names(),
        vec!["Выписка", "Transfers", "Purchases", "Totals"]
    );

    let statement = sheet(&bytes, "Выписка");
    assert_eq!(text(&statement, 5, 11), "Штрихкод");
    assert_eq!(text(&statement, 2, 1), "All wallets");
    let income = find_row(&statement, 5, "5000");
    assert_eq!(text(&statement, income, 1), "Карта");
    assert_eq!(text(&statement, income, 2), "Income");
    assert_eq!(text(&statement, income, 3), "Доход");
    let transfer_out = find_row(&statement, 2, "Перевод: списание");
    assert_eq!(text(&statement, transfer_out, 6), "1000");
    assert_eq!(text(&statement, transfer_out, 9), "→ Наличные");
    assert_eq!(text(&statement, transfer_out + 1, 2), "Transfer in");
    assert_eq!(text(&statement, transfer_out + 1, 9), "← Карта");

    let shop = find_row(&statement, 4, "Сільпо");
    assert_eq!(text(&statement, shop, 6), "350");
    assert_eq!(text(&statement, shop + 1, 4), "Молоко 2,5%");
    assert_eq!(text(&statement, shop + 1, 11), "4820000000017");
    assert_eq!(text(&statement, shop + 1, 12), "2");
    assert_eq!(text(&statement, shop + 1, 13), "l");
    assert_eq!(text(&statement, shop + 1, 14), "45");
    assert_eq!(text(&statement, shop + 1, 15), "90");
    assert_eq!(text(&statement, shop + 2, 4), "Хлеб");
    assert_eq!(text(&statement, shop + 2, 11), "");
    assert_eq!(text(&statement, shop + 3, 4), "Discount");
    assert_eq!(text(&statement, shop + 3, 15), "-10");
    assert_eq!(text(&statement, shop + 4, 4), "Receipt total");
    assert_eq!(text(&statement, shop + 4, 15), "350");
    let market_row = find_row(&statement, 4, "Рынок");
    assert_eq!(text(&statement, market_row, 1), "Наличные");
    assert_eq!(text(&statement, market_row + 1, 11), "2000000000015");
    assert!((0..60).all(|row| text(&statement, row, 5) != "999" && text(&statement, row, 6) != "999"));
    assert!((0..60).all(|row| text(&statement, row, 1) != "Карта Боба"));

    let transfers = sheet(&bytes, "Transfers");
    assert_eq!(text(&transfers, 6, 1), "Карта");
    assert_eq!(text(&transfers, 6, 2), "1000");
    assert_eq!(text(&transfers, 6, 4), "Наличные");
    assert_eq!(text(&transfers, 6, 5), "1000");
    assert_eq!(text(&transfers, 6, 7), "На мелкие расходы");
    assert_eq!(text(&transfers, 7, 1), "");

    let purchases = sheet(&bytes, "Purchases");
    let milk_row = find_row(&purchases, 2, "Молоко 2,5%");
    assert_eq!(text(&purchases, milk_row, 1), "Сільпо");
    assert_eq!(text(&purchases, milk_row, 3), "4820000000017");
    assert_eq!(text(&purchases, milk_row, 7), "90");
    assert_eq!(text(&purchases, milk_row, 9), "Карта");

    let totals = sheet(&bytes, "Totals");
    let card_row = find_row(&totals, 0, "Карта");
    assert_eq!(
        (2..7).map(|column| text(&totals, card_row, column)).collect::<Vec<_>>(),
        vec!["5000", "350", "0", "1000", "3650"]
    );
    let cash_row = find_row(&totals, 0, "Наличные");
    assert_eq!(
        (2..7).map(|column| text(&totals, cash_row, column)).collect::<Vec<_>>(),
        vec!["0", "60", "1000", "0", "940"]
    );

    let (status, _, bytes) = download(&app, &alice, json!({ "from": from, "to": to, "account_id": cash })).await;
    assert_eq!(status, StatusCode::OK);
    let cash_only = sheet(&bytes, "Statement");
    assert_eq!(text(&cash_only, 2, 1), "Наличные");
    assert!((0..40).all(|row| text(&cash_only, row, 4) != "Сільпо"));
    let only_transfers = sheet(&bytes, "Transfers");
    assert_eq!(text(&only_transfers, 6, 1), "Карта");
    assert_eq!(text(&only_transfers, 6, 4), "Наличные");

    let (status, _, bytes) = download(&app, &bob, json!({ "from": from, "to": to })).await;
    assert_eq!(status, StatusCode::OK);
    let bob_sheet = sheet(&bytes, "Statement");
    assert_eq!(text(&bob_sheet, find_row(&bob_sheet, 6, "77"), 1), "Карта Боба");
    assert!((0..40).all(|row| text(&bob_sheet, row, 4) != "Сільпо"));
    assert_eq!(
        download(&app, &bob, json!({ "from": from, "to": to, "account_id": card }))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        download(&app, &bob, json!({ "from": from, "to": to, "owner_id": alice.id }))
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    let (status, _, body) = download(&app, &alice, json!({ "from": to, "to": from })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{}", String::from_utf8_lossy(&body));
    let (long_from, _) = period(24 * 500, 0);
    assert_eq!(
        download(&app, &alice, json!({ "from": long_from, "to": to })).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        download(
            &app,
            &alice,
            json!({ "from": from, "to": to, "labels": { "date_format": "[Red]0.00" } })
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        download(&app, &alice, json!({ "from": from, "to": to, "tz": "Mars/Base" }))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        download(
            &app,
            &alice,
            json!({ "from": from, "to": to, "labels": { "BAD KEY": "x" } })
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
}
