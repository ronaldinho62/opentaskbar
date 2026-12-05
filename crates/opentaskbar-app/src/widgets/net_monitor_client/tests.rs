use super::*;

#[test]
fn an_installed_helper_is_started_and_a_missing_one_is_offered() {
    assert_eq!(after_job(JobResult::Installed(true)), Step::Run(Job::Start));
    assert_eq!(
        after_job(JobResult::Installed(false)),
        Step::Settle(NetMonitorStatus::NotInstalled)
    );
}

#[test]
fn a_started_helper_waits_for_its_first_snapshot() {
    assert_eq!(
        after_job(JobResult::Started(true)),
        Step::Settle(NetMonitorStatus::Starting)
    );
    assert_eq!(
        after_job(JobResult::Started(false)),
        Step::Settle(NetMonitorStatus::Failed)
    );
}

#[test]
fn setup_results_lead_to_the_matching_state() {
    assert_eq!(
        after_job(JobResult::Configured(SetupAction::Install, true)),
        Step::Run(Job::Start)
    );
    assert_eq!(
        after_job(JobResult::Configured(SetupAction::Install, false)),
        Step::Settle(NetMonitorStatus::Failed)
    );
    assert_eq!(
        after_job(JobResult::Configured(SetupAction::Uninstall, true)),
        Step::Settle(NetMonitorStatus::NotInstalled)
    );
    // A declined removal re-reads what is installed instead of assuming.
    assert_eq!(
        after_job(JobResult::Configured(SetupAction::Uninstall, false)),
        Step::Run(Job::Check)
    );
}

#[test]
fn jobs_show_their_own_status() {
    assert_eq!(Job::Check.status(), NetMonitorStatus::Checking);
    assert_eq!(Job::Start.status(), NetMonitorStatus::Starting);
    assert_eq!(
        Job::Setup(SetupAction::Uninstall).status(),
        NetMonitorStatus::Configuring(SetupAction::Uninstall)
    );
}

#[test]
fn a_helper_that_never_publishes_fails_after_the_timeout() {
    let start = Instant::now();
    let mut client = NetMonitorClient {
        status: NetMonitorStatus::Starting,
        start_deadline: Some(start + START_TIMEOUT),
        ..NetMonitorClient::default()
    };
    client.helper_missing(start + Duration::from_secs(1));
    assert_eq!(client.status(), NetMonitorStatus::Starting);
    client.helper_missing(start + START_TIMEOUT);
    assert_eq!(client.status(), NetMonitorStatus::Failed);
}

#[test]
fn a_helper_that_keeps_exiting_is_not_restarted_forever() {
    let mut client = NetMonitorClient {
        status: NetMonitorStatus::Running,
        restarts: MAX_RESTARTS,
        ..NetMonitorClient::default()
    };
    client.helper_missing(Instant::now());
    assert_eq!(client.status(), NetMonitorStatus::Failed);
    assert!(client.job.is_none());
}

#[test]
fn a_new_client_is_idle_and_shows_current_rates() {
    let client = NetMonitorClient::default();
    assert_eq!(client.status(), NetMonitorStatus::Idle);
    assert_eq!(client.window(), TrafficWindow::Now);
    assert_eq!(client.rows(5), []);
}
