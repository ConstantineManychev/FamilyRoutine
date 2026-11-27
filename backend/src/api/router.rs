use std::time::Duration;

use axum::extract::DefaultBodyLimit;
use axum::http::header::{ACCEPT, AUTHORIZATION, CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{HeaderName, HeaderValue, Method};
use axum::routing::{delete, get, patch, post, put};
use axum::Router;
use tower_http::cors::CorsLayer;
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;

use crate::api::{
    ai_handlers, auth_handlers, balance_handlers, bank_handlers, catalog_handlers, dashboard_handlers, energy_handlers,
    ex_handlers, fam_handlers, geo_handlers, item_handlers, notify_handlers, nutrition_handlers, place_handlers,
    planner_handlers, product_cat_handlers, profile_handlers, receipt_handlers, recognize_handlers, routine_handlers,
    statement_handlers, stats_handlers, stock_handlers, study_handlers, training_handlers, tx_handlers, user_handlers,
    wallet_handlers, well_known_handlers, work_handlers,
};
use crate::domain::errors::ApiError;
use crate::security::session::CSRF_HEADER;
use crate::state::AppState;

const MAX_BODY_BYTES: usize = 64 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const RECOGNITION_BODY_BYTES: usize = 8 * 1024 * 1024;
const RECOGNITION_TIMEOUT: Duration = Duration::from_secs(150);
const LABEL_BODY_BYTES: usize = 3 * 1024 * 1024;

pub fn build_router(a_state: AppState) -> Router
{
    let api = Router::new()
        .route("/auth/register", post(auth_handlers::register))
        .route("/auth/login", post(auth_handlers::login))
        .route("/auth/logout", post(auth_handlers::logout))
        .route("/auth/logout-all", post(auth_handlers::logout_all))
        .route("/user/me", get(user_handlers::get_me))
        .route("/user/password", post(profile_handlers::change_password))
        .route("/people", get(profile_handlers::list_people))
        .route(
            "/people/:id",
            get(profile_handlers::get_person).put(profile_handlers::update_person),
        )
        .route(
            "/people/:id/entries",
            get(profile_handlers::list_entries).post(profile_handlers::create_entry),
        )
        .route(
            "/people/:id/entries/:entry_id",
            get(profile_handlers::get_entry)
                .put(profile_handlers::update_entry)
                .delete(profile_handlers::delete_entry),
        )
        .route("/people/:id/metrics/:metric", get(profile_handlers::metric_history))
        .route("/people/:id/training", get(training_handlers::person_training))
        .route(
            "/people/:id/training/sessions/:session_id",
            get(training_handlers::person_session),
        )
        .route(
            "/people/:id/training/exercises/:ex_id/progress",
            get(training_handlers::person_exercise_progress),
        )
        .route("/families/:id/children", post(profile_handlers::create_child))
        .route(
            "/dishes",
            get(nutrition_handlers::list_dishes).post(nutrition_handlers::create_dish),
        )
        .route(
            "/dishes/:id",
            get(nutrition_handlers::get_dish)
                .put(nutrition_handlers::update_dish)
                .delete(nutrition_handlers::delete_dish),
        )
        .route("/nutrition/day", get(nutrition_handlers::nutrition_day))
        .route("/nutrition/entries", post(nutrition_handlers::create_entry))
        .route(
            "/nutrition/entries/:id",
            put(nutrition_handlers::update_entry).delete(nutrition_handlers::delete_entry),
        )
        .route("/nutrition/recent", get(nutrition_handlers::recent_foods))
        .route("/nutrition/cats/:id/estimate", get(nutrition_handlers::cat_estimate))
        .route("/nutrition/copy", post(nutrition_handlers::copy_meals))
        .route(
            "/nutrition/goal",
            get(nutrition_handlers::get_goal).put(nutrition_handlers::save_goal),
        )
        .route("/nutrition/goal/preview", post(nutrition_handlers::preview_goal))
        .route("/people/:id/nutrition/norm", get(nutrition_handlers::person_norm))
        .route("/work/day", get(work_handlers::work_day))
        .route("/work/tasks", post(work_handlers::create_task))
        .route(
            "/work/tasks/:id",
            get(work_handlers::get_task)
                .put(work_handlers::update_task)
                .delete(work_handlers::archive_task),
        )
        .route("/work/tasks/:id/log", post(work_handlers::log_task))
        .route(
            "/study/topics",
            get(study_handlers::list_topics).post(study_handlers::create_topic),
        )
        .route(
            "/study/topics/:id",
            put(study_handlers::update_topic).delete(study_handlers::delete_topic),
        )
        .route(
            "/study/topics/:id/notes",
            get(study_handlers::list_notes).post(study_handlers::create_note),
        )
        .route(
            "/study/notes/:id",
            put(study_handlers::update_note).delete(study_handlers::delete_note),
        )
        .route(
            "/stock/settings",
            get(stock_handlers::get_settings).put(stock_handlers::save_settings),
        )
        .route("/stock", get(stock_handlers::list_stock))
        .route("/stock/lots", post(stock_handlers::create_lot))
        .route(
            "/stock/lots/:id",
            delete(stock_handlers::delete_lot).patch(stock_handlers::set_lot_expiry),
        )
        .route("/stock/lots/:id/waste", post(stock_handlers::waste_lot))
        .route("/stock/write-off", post(stock_handlers::write_off_item))
        .route("/stock/cook", post(stock_handlers::cook))
        .route("/stock/batches", get(stock_handlers::list_batches))
        .route("/stock/moves", get(stock_handlers::list_moves))
        .route("/stock/foods", get(stock_handlers::stock_foods))
        .route(
            "/notifications/settings",
            get(notify_handlers::get_settings).put(notify_handlers::save_settings),
        )
        .route("/notifications", get(notify_handlers::list))
        .route("/notifications/read", post(notify_handlers::mark_read))
        .route("/notifications/push-key", get(notify_handlers::push_key))
        .route("/notifications/push-subs", post(notify_handlers::subscribe))
        .route("/notifications/push-subs/remove", post(notify_handlers::unsubscribe))
        .route("/notifications/upcoming", get(notify_handlers::upcoming))
        .route(
            "/training/programs",
            get(training_handlers::list_programs).post(training_handlers::create_program),
        )
        .route(
            "/training/programs/:id",
            get(training_handlers::get_program)
                .put(training_handlers::update_program)
                .delete(training_handlers::delete_program),
        )
        .route(
            "/training/programs/:id/activate",
            post(training_handlers::activate_program),
        )
        .route("/training/today", put(training_handlers::set_today))
        .route("/training/plan", get(training_handlers::get_plan))
        .route(
            "/training/exercises/:id/progress",
            get(training_handlers::exercise_progress),
        )
        .route(
            "/training/sessions",
            get(training_handlers::list_sessions).post(training_handlers::start_session),
        )
        .route(
            "/training/sessions/:id",
            get(training_handlers::get_session)
                .put(training_handlers::save_session)
                .delete(training_handlers::delete_session),
        )
        .route("/training/sessions/:id/finish", post(training_handlers::finish_session))
        .route("/energy/day", get(energy_handlers::energy_day))
        .route("/energy/marks", post(energy_handlers::set_mark))
        .route("/energy/marks/:id", delete(energy_handlers::delete_mark))
        .route("/dicts", get(user_handlers::get_avail_dicts))
        .route("/features", get(recognize_handlers::features))
        .route(
            "/settings/ai",
            get(ai_handlers::get_settings).put(ai_handlers::save_settings),
        )
        .route(
            "/settings/ai/keys/:provider",
            put(ai_handlers::save_key)
                .patch(ai_handlers::set_model)
                .delete(ai_handlers::delete_key),
        )
        .route("/settings/ai/keys/:provider/models", get(ai_handlers::get_models))
        .route(
            "/dicts/exercises",
            get(ex_handlers::list_exercises).post(ex_handlers::create_exercise),
        )
        .route(
            "/dicts/exercises/:id",
            get(ex_handlers::get_exercise)
                .put(ex_handlers::update_exercise)
                .delete(ex_handlers::delete_exercise),
        )
        .route(
            "/dicts/items",
            get(item_handlers::list_items).post(item_handlers::create_item),
        )
        .route(
            "/dicts/items/:id",
            get(item_handlers::get_item)
                .put(item_handlers::update_item)
                .delete(item_handlers::delete_item),
        )
        .route(
            "/dicts/product-cats",
            get(product_cat_handlers::list_cats).post(product_cat_handlers::create_cat),
        )
        .route(
            "/dicts/product-cats/:id",
            put(product_cat_handlers::update_cat).delete(product_cat_handlers::delete_cat),
        )
        .route("/dicts/product-cats/:id/merge", post(product_cat_handlers::merge_cat))
        .route("/dicts/product-cats/:id/prices", get(product_cat_handlers::cat_prices))
        .route("/dicts/items/:id/prices", get(item_handlers::item_prices))
        .route("/dicts/items/:id/merge", post(item_handlers::merge_item))
        .route("/dicts/items/:id/fill", patch(item_handlers::fill_item))
        .route("/dicts/items/:id/price-history", get(catalog_handlers::price_history))
        .route("/dicts/items/:id/last-price", get(catalog_handlers::last_price))
        .route("/dicts/products/lookup/:barcode", get(catalog_handlers::lookup_product))
        .route(
            "/dicts/items/:id/manual-prices",
            get(item_handlers::list_manual_prices).post(item_handlers::create_manual_price),
        )
        .route(
            "/dicts/items/:id/manual-prices/:price_id",
            axum::routing::delete(item_handlers::delete_manual_price),
        )
        .route("/plan", get(planner_handlers::agenda))
        .route("/plan/time-zones", get(planner_handlers::time_zones))
        .route(
            "/plan/events",
            get(planner_handlers::list_events).post(planner_handlers::create_event),
        )
        .route(
            "/plan/events/:id",
            get(planner_handlers::get_event)
                .put(planner_handlers::update_event)
                .delete(planner_handlers::delete_event),
        )
        .route(
            "/plan/events/:id/occurrences/:date",
            get(planner_handlers::occurrence_details).put(planner_handlers::save_occurrence),
        )
        .route(
            "/plan/events/:id/occurrences/:date/content",
            put(planner_handlers::save_occurrence_content).delete(planner_handlers::reset_occurrence_content),
        )
        .route(
            "/plan/events/:id/occurrences/:date/start",
            post(planner_handlers::start_occurrence),
        )
        .route(
            "/families",
            get(fam_handlers::list_families).post(fam_handlers::create_family),
        )
        .route(
            "/families/:id",
            get(fam_handlers::get_family)
                .put(fam_handlers::rename_family)
                .delete(fam_handlers::delete_family),
        )
        .route("/families/:id/leave", post(fam_handlers::leave_family))
        .route("/families/:id/transfer", post(fam_handlers::transfer_ownership))
        .route(
            "/families/:id/members/:user_id",
            put(fam_handlers::update_member_role).delete(fam_handlers::remove_member),
        )
        .route(
            "/families/:id/invites",
            get(fam_handlers::list_family_invites).post(fam_handlers::create_invite),
        )
        .route(
            "/families/:id/invites/:invite_id",
            axum::routing::delete(fam_handlers::revoke_family_invite),
        )
        .route("/invites/accept", post(fam_handlers::accept_invite))
        .route("/routine/marks", post(routine_handlers::create_mark))
        .route(
            "/routine/marks/:id",
            get(routine_handlers::mark_details)
                .put(routine_handlers::update_mark)
                .delete(routine_handlers::delete_mark),
        )
        .route(
            "/routine/marks/:id/meal-entries",
            put(routine_handlers::link_mark_meals),
        )
        .route("/routine/current", get(routine_handlers::current_mark))
        .route("/routine/timeline", get(routine_handlers::timeline))
        .route(
            "/dashboards",
            get(dashboard_handlers::list_dashboards).post(dashboard_handlers::create_dashboard),
        )
        .route(
            "/dashboards/:id",
            put(dashboard_handlers::rename_dashboard).delete(dashboard_handlers::delete_dashboard),
        )
        .route("/dashboards/:id/widgets", post(dashboard_handlers::add_widget))
        .route(
            "/dashboards/:id/widgets/order",
            put(dashboard_handlers::reorder_widgets),
        )
        .route(
            "/dashboards/:id/widgets/:widget_id",
            axum::routing::delete(dashboard_handlers::delete_widget),
        )
        .route("/currencies", get(wallet_handlers::list_currencies))
        .route("/banks/connections", get(bank_handlers::list_connections))
        .route(
            "/banks/connections/:id",
            axum::routing::delete(bank_handlers::delete_connection),
        )
        .route("/banks/connections/:id/sync", post(bank_handlers::request_sync))
        .route("/banks/monobank", post(bank_handlers::connect_monobank))
        .route("/banks/enable-banking/aspsps", get(bank_handlers::list_aspsps))
        .route("/banks/enable-banking/start", post(bank_handlers::start_bank_auth))
        .route(
            "/banks/enable-banking/complete",
            post(bank_handlers::complete_bank_auth),
        )
        .route(
            "/transactions",
            get(tx_handlers::list_transactions).post(tx_handlers::create_transaction),
        )
        .route(
            "/transactions/:id",
            put(tx_handlers::update_transaction).delete(tx_handlers::delete_transaction),
        )
        .route("/transfers", post(tx_handlers::create_transfer))
        .route("/transfers/:id", axum::routing::delete(tx_handlers::delete_transfer))
        .route("/merchants", get(tx_handlers::list_merchants))
        .route(
            "/merchants/:id/place",
            put(place_handlers::link_merchant).delete(place_handlers::unlink_merchant),
        )
        .route(
            "/receipts",
            get(receipt_handlers::list_receipts).post(receipt_handlers::create_receipt),
        )
        .route(
            "/receipts/:id",
            get(receipt_handlers::get_receipt)
                .put(receipt_handlers::update_receipt)
                .delete(receipt_handlers::delete_receipt),
        )
        .route("/stats/cashflow", get(stats_handlers::cashflow))
        .route("/stats/categories", get(stats_handlers::categories))
        .route("/finance/statement", post(statement_handlers::finance_statement))
        .route(
            "/wallets",
            get(wallet_handlers::list_wallets).post(wallet_handlers::create_wallet),
        )
        .route(
            "/wallets/:id",
            get(wallet_handlers::get_wallet)
                .put(wallet_handlers::update_wallet)
                .delete(wallet_handlers::delete_wallet),
        )
        .route("/wallets/:id/archive", put(wallet_handlers::archive_wallet))
        .route("/wallets/:id/shares/:family_id", put(wallet_handlers::share_wallet))
        .route(
            "/wallets/:id/balance-docs",
            get(balance_handlers::list_balance_docs).post(balance_handlers::create_balance_doc),
        )
        .route(
            "/balance-docs/:id",
            put(balance_handlers::update_balance_doc).delete(balance_handlers::delete_balance_doc),
        )
        .route("/balance-docs/:id/write-offs", post(balance_handlers::create_write_off))
        .route("/geo/countries", get(geo_handlers::list_countries))
        .route(
            "/geo/countries/:id/cities",
            get(geo_handlers::list_cities).post(geo_handlers::create_city),
        )
        .route(
            "/geo/cities/:id",
            put(geo_handlers::update_city).delete(geo_handlers::delete_city),
        )
        .route(
            "/geo/cities/:id/streets",
            get(geo_handlers::list_streets).post(geo_handlers::create_street),
        )
        .route(
            "/geo/streets/:id",
            put(geo_handlers::update_street).delete(geo_handlers::delete_street),
        )
        .route(
            "/places",
            get(place_handlers::list_places).post(place_handlers::create_place),
        )
        .route(
            "/places/:id",
            get(place_handlers::get_place)
                .put(place_handlers::update_place)
                .delete(place_handlers::delete_place),
        )
        .route("/places/:id/family", put(place_handlers::share_place))
        .layer(TimeoutLayer::new(REQUEST_TIMEOUT));

    let recognition = Router::new()
        .route("/receipts/recognize", post(recognize_handlers::recognize_receipt))
        .layer(DefaultBodyLimit::max(RECOGNITION_BODY_BYTES))
        .layer(TimeoutLayer::new(RECOGNITION_TIMEOUT));

    let labels = Router::new()
        .route("/dicts/products/label", post(catalog_handlers::recognize_label))
        .layer(DefaultBodyLimit::max(LABEL_BODY_BYTES))
        .layer(TimeoutLayer::new(RECOGNITION_TIMEOUT));

    let api = api
        .merge(recognition)
        .merge(labels)
        .fallback(|| async { ApiError::NotFound });

    let router = Router::new()
        .route("/", get(|| async { "FamilyRoutine API" }))
        .route("/health", get(|| async { "ok" }))
        .route("/.well-known/assetlinks.json", get(well_known_handlers::asset_links))
        .nest("/api", api)
        .fallback(|| async { ApiError::NotFound })
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .layer(TimeoutLayer::new(RECOGNITION_TIMEOUT))
        .layer(SetResponseHeaderLayer::overriding(
            CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static("x-content-type-options"),
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static("x-frame-options"),
            HeaderValue::from_static("DENY"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static("referrer-policy"),
            HeaderValue::from_static("no-referrer"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static("content-security-policy"),
            HeaderValue::from_static("default-src 'none'; frame-ancestors 'none'"),
        ));

    let router = if a_state.cfg.is_cookie_secure
    {
        router.layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static("strict-transport-security"),
            HeaderValue::from_static("max-age=31536000; includeSubDomains"),
        ))
    }
    else
    {
        router
    };

    let router = match build_cors(&a_state)
    {
        Some(cors) => router.layer(cors),
        None => router,
    };

    router.layer(TraceLayer::new_for_http()).with_state(a_state)
}

fn build_cors(a_state: &AppState) -> Option<CorsLayer>
{
    if a_state.cfg.allowed_origins.is_empty()
    {
        return None;
    }

    Some(
        CorsLayer::new()
            .allow_origin(a_state.cfg.allowed_origins.clone())
            .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
            .allow_headers([
                AUTHORIZATION,
                ACCEPT,
                CONTENT_TYPE,
                HeaderName::from_static(CSRF_HEADER),
            ])
            .allow_credentials(true)
            .max_age(Duration::from_secs(600)),
    )
}
