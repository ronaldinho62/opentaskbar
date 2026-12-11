use super::*;

// Fixed reference timestamp: 2026-12-06T12:00:00Z (December has 31 days).
fn ref_now() -> i64 {
    parse_iso8601_unix_secs("2026-12-06T12:00:00Z").unwrap()
}

#[test]
fn aggregate_reports_rate_limit_only_when_all_configured_providers_are_limited() {
    let limited = FinanceProviderSnapshot {
        error: Some(FinanceError::RateLimited),
        ..Default::default()
    };
    let mut providers = [
        (FinanceWidget::Stripe, true, limited),
        (
            FinanceWidget::Polar,
            false,
            FinanceProviderSnapshot::default(),
        ),
    ];
    assert!(aggregate_total_revenue(&providers, 1_000.0, ref_now()).all_rate_limited);
    providers[1].1 = true;
    assert!(!aggregate_total_revenue(&providers, 1_000.0, ref_now()).all_rate_limited);
    assert!(!aggregate_total_revenue(&[], 1_000.0, ref_now()).all_rate_limited);
}

#[test]
fn finance_updates_wake_matching_flyouts_until_the_listener_is_dropped() {
    fn listener() -> (Arc<FinanceListener>, std::sync::mpsc::Receiver<()>) {
        let (send, recv) = std::sync::mpsc::channel();
        (
            Arc::new(move || {
                let _sent = send.send(());
            }),
            recv,
        )
    }
    let (stripe, stripe_updates) = listener();
    let (total, total_updates) = listener();
    subscribe_finance_updates(FinanceWidget::Stripe, &stripe);
    subscribe_finance_updates(FinanceWidget::TotalRevenue, &total);

    notify_finance_update(FinanceWidget::Polar);
    assert_eq!(total_updates.try_recv(), Ok(()));
    assert_eq!(
        stripe_updates.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Empty)
    );

    notify_finance_update(FinanceWidget::Stripe);
    assert_eq!(stripe_updates.try_recv(), Ok(()));
    assert_eq!(total_updates.try_recv(), Ok(()));

    drop(stripe);
    notify_finance_update(FinanceWidget::Stripe);
    assert_eq!(
        stripe_updates.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Disconnected)
    );
    assert_eq!(total_updates.try_recv(), Ok(()));
}

#[test]
fn stripe_fixture_sums_30d_net_excludes_payouts_and_buckets_14d() {
    let now = ref_now();
    let today = now - 3_600;
    let two_days_ago = now - 2 * 86_400;
    let twenty_days_ago = now - 20 * 86_400;
    let forty_days_ago = now - 40 * 86_400;
    let json = format!(
        r#"{{
          "data": [
            {{"id": "txn_1", "type": "charge", "amount": 50000, "fee": 1480, "net": 48520, "currency": "usd", "created": {today}}},
            {{"id": "txn_2", "type": "charge", "amount": 20000, "fee": 610, "net": 19390, "currency": "usd", "created": {two_days_ago}}},
            {{"id": "txn_3", "type": "refund", "amount": -5000, "fee": 0, "net": -5000, "currency": "usd", "created": {two_days_ago}}},
            {{"id": "txn_4", "type": "payout", "amount": -60000, "fee": 0, "net": -60000, "currency": "usd", "created": {today}}},
            {{"id": "txn_5", "type": "charge", "amount": 10000, "fee": 320, "net": 9680, "currency": "usd", "created": {twenty_days_ago}}},
            {{"id": "txn_old", "type": "charge", "amount": 99900, "fee": 0, "net": 99900, "currency": "usd", "created": {forty_days_ago}}}
          ]
        }}"#
    );
    let m = parse_stripe_balance_transactions(&json, now).unwrap();
    assert_eq!(m.currency, "USD");
    assert_eq!(m.tx_count_30d, 4);
    assert!((m.net_30d - 725.90).abs() < 0.01, "got {}", m.net_30d);
    assert!((m.net_14d - 629.10).abs() < 0.01, "got {}", m.net_14d);
    assert!((m.daily_14d[13] - 485.20).abs() < 0.01);
    assert!((m.daily_14d[11] - 143.90).abs() < 0.01);
}

#[test]
fn polar_fixture_sums_30d_net_and_subtracts_refunds() {
    let now = ref_now();
    let json = r#"{
      "items": [
        {"id": "ord_1", "created_at": "2026-12-06T09:00:00Z", "status": "paid", "paid": true, "net_amount": 12000, "refunded_amount": 0, "currency": "usd"},
        {"id": "ord_2", "created_at": "2026-12-01T14:00:00Z", "status": "partially_refunded", "paid": true, "net_amount": 8000, "refunded_amount": 2000, "currency": "usd"},
        {"id": "ord_3", "created_at": "2026-12-02T14:00:00Z", "status": "pending", "paid": false, "net_amount": 9900, "refunded_amount": 0, "currency": "usd"},
        {"id": "ord_4", "created_at": "2026-11-15T10:00:00Z", "status": "paid", "paid": true, "net_amount": 5000, "refunded_amount": 0, "currency": "usd"},
        {"id": "ord_old", "created_at": "2026-10-01T10:00:00Z", "status": "paid", "paid": true, "net_amount": 50000, "refunded_amount": 0, "currency": "usd"}
      ]
    }"#;
    let m = parse_polar_orders(json, now).unwrap();
    assert_eq!(m.tx_count_30d, 3);
    assert!((m.net_30d - 230.0).abs() < 0.01);
    assert!((m.net_14d - 180.0).abs() < 0.01);
    assert!((m.daily_14d[13] - 120.0).abs() < 0.01);
    assert!((m.daily_14d[8] - 60.0).abs() < 0.01);
}

#[test]
fn lemon_squeezy_fixture_sums_net_after_tax_and_refunds() {
    let now = ref_now();
    let json = r#"{
      "data": [
        {
          "id": "1",
          "type": "orders",
          "attributes": {
            "status": "paid",
            "currency": "USD",
            "total_usd": 5500,
            "tax_usd": 500,
            "refunded": false,
            "refunded_amount_usd": 0,
            "created_at": "2026-12-06T08:00:00.000000Z"
          }
        },
        {
          "id": "2",
          "type": "orders",
          "attributes": {
            "status": "partial_refund",
            "currency": "USD",
            "total_usd": 11000,
            "tax_usd": 1000,
            "refunded": false,
            "refunded_amount_usd": 2500,
            "created_at": "2026-12-04T08:00:00.000000Z"
          }
        },
        {
          "id": "3",
          "type": "orders",
          "attributes": {
            "status": "refunded",
            "currency": "USD",
            "total_usd": 4000,
            "tax_usd": 0,
            "refunded": true,
            "refunded_amount_usd": 0,
            "created_at": "2026-12-03T08:00:00.000000Z"
          }
        },
        {
          "id": "4",
          "type": "orders",
          "attributes": {
            "status": "failed",
            "currency": "USD",
            "total_usd": 9900,
            "tax_usd": 0,
            "created_at": "2026-12-05T08:00:00.000000Z"
          }
        }
      ]
    }"#;
    let m = parse_lemon_squeezy_orders(json, now).unwrap();
    assert_eq!(m.tx_count_30d, 3);
    assert!((m.net_30d - 125.0).abs() < 0.01);
    assert!((m.daily_14d[13] - 50.0).abs() < 0.01);
    assert!((m.daily_14d[11] - 75.0).abs() < 0.01);
}

#[test]
fn paddle_fixture_uses_adjusted_earnings_and_handles_billed_status() {
    let now = ref_now();
    let json = r#"{
      "data": [
        {
          "id": "txn_01",
          "status": "completed",
          "currency_code": "USD",
          "billed_at": "2026-12-06T05:00:00Z",
          "details": {
            "totals": {"subtotal": "10000", "tax": "0", "total": "10000", "fee": "550", "earnings": "9450", "currency_code": "USD"},
            "adjusted_totals": {"subtotal": "10000", "tax": "0", "total": "10000", "fee": "550", "earnings": "9450", "currency_code": "USD"}
          }
        },
        {
          "id": "txn_02",
          "status": "billed",
          "currency_code": "USD",
          "created_at": "2026-12-05T10:00:00Z",
          "details": {
            "totals": {"subtotal": "5000", "tax": "0", "total": "5000", "fee": "300", "earnings": "4700", "currency_code": "USD"}
          }
        },
        {
          "id": "txn_03",
          "status": "draft",
          "currency_code": "USD",
          "created_at": "2026-12-06T06:00:00Z",
          "details": {
            "totals": {"earnings": "99999", "currency_code": "USD"}
          }
        }
      ]
    }"#;
    let m = parse_paddle_transactions(json, now).unwrap();
    assert_eq!(m.tx_count_30d, 2);
    assert!((m.net_30d - 141.50).abs() < 0.01);
    assert!((m.daily_14d[13] - 94.50).abs() < 0.01);
    assert!((m.daily_14d[12] - 47.00).abs() < 0.01);
}

#[test]
fn gumroad_fixture_subtracts_fees_and_skips_refunds_and_chargebacks() {
    let now = ref_now();
    let json = r#"{
      "success": true,
      "sales": [
        {"id": "s1", "created_at": "2026-12-06T07:00:00Z", "price": 2900, "gumroad_fee": 340, "refunded": false, "chargedback": false},
        {"id": "s2", "created_at": "2026-12-01T12:00:00Z", "price": 4900, "gumroad_fee": 540, "refunded": false, "chargedback": false},
        {"id": "s3", "created_at": "2026-12-05T12:00:00Z", "price": 2900, "gumroad_fee": 340, "refunded": true, "chargedback": false},
        {"id": "s4", "created_at": "2026-12-04T12:00:00Z", "price": 5000, "gumroad_fee": 500, "refunded": false, "chargedback": true}
      ]
    }"#;
    let m = parse_gumroad_sales(json, now).unwrap();
    assert_eq!(m.tx_count_30d, 2);
    assert!((m.net_30d - 69.20).abs() < 0.01);
    assert!((m.daily_14d[13] - 25.60).abs() < 0.01);
    assert!((m.daily_14d[8] - 43.60).abs() < 0.01);
}

#[test]
fn dodo_fixture_parses_succeeded_settlement_amounts() {
    let now = ref_now();
    let json = r#"{
      "items": [
        {"payment_id": "pay_1", "status": "succeeded", "total_amount": 4000, "settlement_amount": 3820, "currency": "USD", "created_at": "2026-12-06T04:00:00Z"},
        {"payment_id": "pay_2", "status": "succeeded", "total_amount": 2500, "tax": 250, "fee": 100, "currency": "USD", "created_at": "2026-11-28T10:00:00Z"},
        {"payment_id": "pay_3", "status": "failed", "total_amount": 9000, "settlement_amount": 8500, "currency": "USD", "created_at": "2026-12-05T10:00:00Z"}
      ]
    }"#;
    let m = parse_dodo_payments(json, now).unwrap();
    assert_eq!(m.tx_count_30d, 2);
    assert!((m.net_30d - 59.70).abs() < 0.01);
    assert!((m.daily_14d[13] - 38.20).abs() < 0.01);
    assert!((m.daily_14d[5] - 21.50).abs() < 0.01);
}

#[test]
fn shopify_fixture_parses_net_sales_with_timezone_offsets_and_skips_cancelled() {
    let now = ref_now();
    let json = r#"{
      "orders": [
        {"id": 1, "created_at": "2026-12-06T08:00:00-05:00", "currency": "USD", "financial_status": "paid", "cancelled_at": null, "current_subtotal_price": "149.50"},
        {"id": 2, "created_at": "2026-12-03T15:00:00+03:00", "currency": "USD", "financial_status": "partially_refunded", "cancelled_at": null, "current_subtotal_price": "80.25"},
        {"id": 3, "created_at": "2026-12-05T10:00:00Z", "currency": "USD", "financial_status": "paid", "cancelled_at": "2026-12-05T11:00:00Z", "current_subtotal_price": "999.00"},
        {"id": 4, "created_at": "2026-12-04T10:00:00Z", "currency": "USD", "financial_status": "refunded", "cancelled_at": null, "current_subtotal_price": "120.00"}
      ]
    }"#;
    let m = parse_shopify_orders(json, now).unwrap();
    assert_eq!(m.tx_count_30d, 2);
    assert!((m.net_30d - 229.75).abs() < 0.01);
    assert!((m.daily_14d[13] - 149.50).abs() < 0.01);
    assert!((m.daily_14d[10] - 80.25).abs() < 0.01);
}

#[test]
fn total_revenue_aggregation_and_goal_pace_math() {
    let now = ref_now(); // December 2026 (31 days)
    let mut stripe_daily = [0.0; 14];
    stripe_daily[13] = 2_800.0;
    let mut polar_daily = [0.0; 14];
    polar_daily[13] = 1_400.0;
    polar_daily[12] = 2_800.0;

    let stripe = FinanceProviderSnapshot {
        metrics: Some(FinanceProviderMetrics {
            net_30d: 9_000.0,
            net_14d: 2_800.0,
            daily_14d: stripe_daily,
            tx_count_30d: 40,
            currency: "USD".to_owned(),
        }),
        ..Default::default()
    };
    let polar = FinanceProviderSnapshot {
        metrics: Some(FinanceProviderMetrics {
            net_30d: 6_000.0,
            net_14d: 4_200.0,
            daily_14d: polar_daily,
            tx_count_30d: 25,
            currency: "USD".to_owned(),
        }),
        ..Default::default()
    };
    let unconfigured = FinanceProviderSnapshot {
        metrics: Some(FinanceProviderMetrics {
            net_30d: 99_999.0,
            ..Default::default()
        }),
        ..Default::default()
    };

    let summary = aggregate_total_revenue(
        &[
            (FinanceWidget::Stripe, true, stripe),
            (FinanceWidget::Polar, true, polar),
            (FinanceWidget::Gumroad, false, unconfigured),
        ],
        20_000.0,
        now,
    );
    assert_eq!(summary.configured_count, 2);
    assert_eq!(summary.connected_count, 2);
    assert!((summary.total_net_30d - 15_000.0).abs() < 0.01);
    assert!((summary.total_net_14d - 7_000.0).abs() < 0.01);
    assert!((summary.daily_14d[13] - 4_200.0).abs() < 0.01);
    assert!((summary.daily_14d[12] - 2_800.0).abs() < 0.01);
    // Goal % = 15,000 / 20,000 = 75.0%
    assert!((summary.goal_pct - 75.0).abs() < 0.01);
    assert!((summary.goal_ratio - 0.75).abs() < 0.001);
    // 14d daily run rate = 7,000 / 14 = $500/day; December has 31 days => projected = $15,500 => 77.5% pace
    assert!((summary.projected_month_usd - 15_500.0).abs() < 0.01);
    assert!((summary.month_pace_pct - 77.5).abs() < 0.01);
    assert_eq!(summary.breakdown.len(), 2);
    assert_eq!(summary.breakdown[0].0, FinanceWidget::Stripe);
    assert_eq!(summary.breakdown[1].0, FinanceWidget::Polar);

    // Non-USD providers must never be silently mixed into the USD total.
    let eur_paddle = FinanceProviderSnapshot {
        metrics: Some(FinanceProviderMetrics {
            net_30d: 1_200.0,
            currency: "EUR".to_owned(),
            ..Default::default()
        }),
        ..Default::default()
    };
    let mixed =
        aggregate_total_revenue(&[(FinanceWidget::Paddle, true, eur_paddle)], 10_000.0, now);
    assert_eq!(mixed.connected_count, 1);
    assert!((mixed.total_net_30d - 0.0).abs() < 0.01);
    assert_eq!(mixed.breakdown.len(), 0);
}

#[test]
fn http_401_and_429_retry_after_classification() {
    assert_eq!(
        classify_http_error(401, None),
        (FinanceError::Unauthorized, FINANCE_CACHE_TTL)
    );
    assert_eq!(
        classify_http_error(403, None),
        (FinanceError::Unauthorized, FINANCE_CACHE_TTL)
    );
    assert_eq!(
        classify_http_error(429, None),
        (
            FinanceError::RateLimited,
            Duration::from_secs(FINANCE_RATE_LIMIT_DEFAULT_SECS)
        )
    );
    assert_eq!(
        classify_http_error(429, Some(180)),
        (FinanceError::RateLimited, Duration::from_mins(3))
    );
    // Retry-After is clamped into [60s, 3600s].
    assert_eq!(
        classify_http_error(429, Some(5)),
        (
            FinanceError::RateLimited,
            Duration::from_secs(FINANCE_RATE_LIMIT_MIN_SECS)
        )
    );
    assert_eq!(
        classify_http_error(429, Some(99_999)),
        (
            FinanceError::RateLimited,
            Duration::from_secs(FINANCE_RATE_LIMIT_MAX_SECS)
        )
    );
    assert_eq!(
        classify_http_error(503, None),
        (FinanceError::Network, FINANCE_ERROR_RETRY_TTL)
    );
}

#[test]
fn request_builder_matches_official_endpoints_and_enforces_shopify_domain() {
    let now = ref_now();
    let stripe = build_provider_request(FinanceWidget::Stripe, "rk_live_test", "", now).unwrap();
    assert_eq!(stripe.host, "api.stripe.com");
    assert!(
        stripe
            .path
            .starts_with("/v1/balance_transactions?limit=100&created[gte]=")
    );
    assert_eq!(stripe.auth_header_name, "Authorization");
    assert_eq!(stripe.auth_header_value, "Bearer rk_live_test");

    let ls = build_provider_request(FinanceWidget::LemonSqueezy, "ls_key", "", now).unwrap();
    assert_eq!(ls.host, "api.lemonsqueezy.com");
    assert_eq!(ls.path, "/v1/orders?page[size]=100");
    assert_eq!(ls.extra_accept, Some("application/vnd.api+json"));

    let gum = build_provider_request(FinanceWidget::Gumroad, "gum_key", "", now).unwrap();
    assert_eq!(gum.host, "api.gumroad.com");
    assert_eq!(gum.path, "/v2/sales?after=2026-11-06");

    let shop_ok = build_provider_request(
        FinanceWidget::Shopify,
        "shpat_test",
        "https://acme-store.myshopify.com/",
        now,
    )
    .unwrap();
    assert_eq!(shop_ok.host, "acme-store.myshopify.com");
    assert_eq!(
        shop_ok.path,
        "/admin/api/2025-01/orders.json?status=any&limit=250&created_at_min=2026-11-06T12:00:00Z"
    );
    assert_eq!(shop_ok.auth_header_name, "X-Shopify-Access-Token");
    assert_eq!(shop_ok.auth_header_value, "shpat_test");

    assert_eq!(
        build_provider_request(
            FinanceWidget::Shopify,
            "shpat_test",
            "http://acme.myshopify.com",
            now
        ),
        Err(FinanceError::InvalidDomain)
    );
    assert_eq!(
        build_provider_request(
            FinanceWidget::Shopify,
            "shpat_test",
            "evil.example.com",
            now
        ),
        Err(FinanceError::InvalidDomain)
    );
}

#[test]
fn opt_in_default_settings_trigger_zero_finance_polls() {
    let settings = DockSettings::default();
    assert_eq!(active_finance_providers(&settings), []);
    assert_eq!(parse_finance_goal_usd("$25,000"), Some(25_000.0));
    assert_eq!(parse_finance_goal_usd("0"), None);
    assert_eq!(parse_finance_goal_usd("abc"), None);
}

#[test]
fn invalidate_bumps_generation_and_preserves_in_flight() {
    // Secret rotation mid-fetch: invalidation must clear data and arm the
    // generation guard WITHOUT clearing in_flight (the running worker owns
    // it), so no second fetch spawns concurrently and the stale completion
    // is dropped instead of resurrecting the entry.
    let provider = FinanceWidget::Stripe;
    {
        let mut map = FINANCE_CACHE.lock().unwrap();
        let entry = map.entry(provider).or_default();
        entry.generation = 7;
        entry.in_flight = true;
        entry.snapshot.loading = true;
        entry.next_poll_at = Some(std::time::Instant::now());
        drop(map);
    }
    invalidate_finance_cache(provider);
    let (generation, in_flight, loading, next_poll_at, rate_limit_until) = {
        let map = FINANCE_CACHE.lock().unwrap();
        let entry = map.get(&provider).expect("entry kept after invalidate");
        let snapshot = (
            entry.generation,
            entry.in_flight,
            entry.snapshot.loading,
            entry.next_poll_at,
            entry.rate_limit_until,
        );
        drop(map);
        snapshot
    };
    assert_eq!(generation, 8);
    assert!(in_flight, "in-flight worker still owns the flag");
    assert!(!loading);
    assert!(next_poll_at.is_none());
    assert!(rate_limit_until.is_none());
}
