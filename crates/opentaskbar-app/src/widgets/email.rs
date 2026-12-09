use crate::ui::flyout::FlyoutButton;
use crate::widgets::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct EmailActivityDisplay {
    pub total_unread: Option<u32>,
    pub accounts: Vec<telemetry::EmailAccountSnapshot>,
    pub state_key: &'static str,
    pub stale: bool,
}

pub(crate) fn email_activity_display_from_shared(
    cache: &std::sync::Arc<std::sync::Mutex<telemetry::EmailActivityCache>>,
) -> EmailActivityDisplay {
    let guard = match cache.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    let snapshot = guard.snapshot.as_ref();
    EmailActivityDisplay {
        total_unread: snapshot.and_then(telemetry::EmailActivitySnapshot::total_unread),
        accounts: snapshot.map_or_else(Vec::new, |value| value.accounts.clone()),
        state_key: email_activity_state_key(guard.state),
        stale: guard.state != telemetry::EmailActivityState::Available
            && snapshot.is_some_and(|value| value.accounts.iter().any(|account| account.stale)),
    }
}

pub(crate) fn email_activity_state_key(state: telemetry::EmailActivityState) -> &'static str {
    match state {
        telemetry::EmailActivityState::Idle | telemetry::EmailActivityState::Loading => {
            "EmailLoading"
        }
        telemetry::EmailActivityState::ClientIdMissing => "EmailClientIdMissing",
        telemetry::EmailActivityState::ClientIdChanged => "EmailClientIdChanged",
        telemetry::EmailActivityState::NotConnected => "EmailNotConnected",
        telemetry::EmailActivityState::Available => "EmailAvailable",
        telemetry::EmailActivityState::Partial => "EmailPartial",
        telemetry::EmailActivityState::AuthenticationRequired => "EmailAuthenticationRequired",
        telemetry::EmailActivityState::PermissionDenied => "EmailPermissionDenied",
        telemetry::EmailActivityState::RateLimited => "EmailRateLimited",
        telemetry::EmailActivityState::Failed => "EmailFailed",
    }
}

pub(crate) fn email_account_state_key(state: telemetry::EmailAccountState) -> &'static str {
    match state {
        telemetry::EmailAccountState::Available => "EmailAvailable",
        telemetry::EmailAccountState::AuthenticationRequired => "EmailAuthenticationRequired",
        telemetry::EmailAccountState::PermissionDenied => "EmailPermissionDenied",
        telemetry::EmailAccountState::RateLimited => "EmailRateLimited",
        telemetry::EmailAccountState::Failed => "EmailFailed",
    }
}

pub(crate) fn email_account_value(account: &telemetry::EmailAccountSnapshot) -> String {
    account.unread_count.filter(|_| !account.stale).map_or_else(
        || loc::t(email_account_state_key(account.state)),
        |count| count.to_string(),
    )
}

pub(crate) fn email_chip_text(display: &EmailActivityDisplay) -> (String, String) {
    let top = display.total_unread.map_or_else(
        || loc::t("WidgetEmail"),
        |count| loc::t_fmt("EmailUnreadCount", &[&count.to_string()]),
    );
    let connected = display
        .accounts
        .iter()
        .filter(|account| account.unread_count.is_some())
        .count();
    let bottom = if display.stale || connected == 0 {
        loc::t(display.state_key)
    } else {
        loc::t_fmt(
            "EmailConnectedAccounts",
            &[&display.accounts.len().to_string()],
        )
    };
    (top, bottom)
}

impl WidgetRuntime {
    pub(crate) fn email_activity_spec(
        &self,
        display: &EmailActivityDisplay,
        settings: &DockSettings,
        is_dark: bool,
    ) -> FlyoutSpec {
        let account_count = display.accounts.len();
        let subtitle = if account_count == 0 {
            loc::t(display.state_key)
        } else {
            loc::t_fmt("EmailConnectedAccounts", &[&account_count.to_string()])
        };
        let mut blocks = vec![FlyoutBlock::HeroHeader {
            glyph: 0xe7f4,
            glyph_color: design::palette(is_dark).widget_accent,
            title: loc::t("WidgetEmail"),
            subtitle: Some(subtitle),
            right_value: Some(display.total_unread.map_or_else(
                || loc::t(display.state_key),
                |count| loc::t_fmt("EmailUnreadCount", &[&count.to_string()]),
            )),
        }];
        if let Some(count) = display.total_unread {
            blocks.push(FlyoutBlock::MetricColumns(vec![(
                loc::t("EmailUnread"),
                count.to_string(),
            )]));
        }
        for account in &display.accounts {
            blocks.push(FlyoutBlock::StatRow {
                label: account.address.clone(),
                value: email_account_value(account),
            });
        }
        if display.accounts.is_empty() || display.stale {
            blocks.push(FlyoutBlock::Note(loc::t(display.state_key)));
        }
        let mut actions = Vec::new();
        if settings.email_client_id().is_empty() {
            actions.push(FlyoutButton::new(
                1,
                loc::t("EmailConfigureClientId"),
                false,
            ));
        } else {
            actions.push(FlyoutButton::new(1, loc::t("EmailOpenInbox"), false).with_glyph(0xE715));
        }
        actions.push(FlyoutButton::new(2, loc::t("AiUsageRefresh"), false).with_glyph(0xE72C));
        blocks.push(FlyoutBlock::ButtonBar(actions));
        FlyoutSpec {
            atmosphere: None,
            title: String::new(),
            subtitle: None,
            width_dips: 440.0,
            blocks,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chip_keeps_zero_unread_for_a_current_account() {
        let available = EmailActivityDisplay {
            total_unread: Some(0),
            accounts: vec![telemetry::EmailAccountSnapshot {
                address: "account@example.com".to_owned(),
                unread_count: Some(0),
                state: telemetry::EmailAccountState::Available,
                stale: false,
            }],
            state_key: "EmailAvailable",
            stale: false,
        };
        let (top, bottom) = email_chip_text(&available);
        assert_eq!(top, loc::t_fmt("EmailUnreadCount", &["0"]));
        assert_eq!(bottom, loc::t_fmt("EmailConnectedAccounts", &["1"]));
    }

    #[test]
    fn chip_hides_stale_unread_counts_and_shows_the_account_error() {
        let cache = std::sync::Arc::new(std::sync::Mutex::new(
            telemetry::EmailActivityCache::default(),
        ));
        {
            let mut guard = cache.lock().expect("test cache lock");
            guard.state = telemetry::EmailActivityState::AuthenticationRequired;
            guard.snapshot = Some(telemetry::EmailActivitySnapshot {
                accounts: vec![telemetry::EmailAccountSnapshot {
                    address: "account@example.com".to_owned(),
                    unread_count: Some(8),
                    state: telemetry::EmailAccountState::AuthenticationRequired,
                    stale: true,
                }],
                retrieved_at_unix: 0,
            });
        }
        let display = email_activity_display_from_shared(&cache);
        let (top, bottom) = email_chip_text(&display);
        assert_eq!(top, loc::t("WidgetEmail"));
        assert_eq!(bottom, loc::t("EmailAuthenticationRequired"));
    }

    #[test]
    fn account_value_preserves_current_zero_and_hides_stale_count() {
        let current = telemetry::EmailAccountSnapshot {
            address: "account@example.com".to_owned(),
            unread_count: Some(0),
            state: telemetry::EmailAccountState::Available,
            stale: false,
        };
        assert_eq!(email_account_value(&current), "0");

        let stale = telemetry::EmailAccountSnapshot {
            address: "account@example.com".to_owned(),
            unread_count: Some(8),
            state: telemetry::EmailAccountState::AuthenticationRequired,
            stale: true,
        };
        assert_eq!(
            email_account_value(&stale),
            loc::t("EmailAuthenticationRequired")
        );
    }
}
