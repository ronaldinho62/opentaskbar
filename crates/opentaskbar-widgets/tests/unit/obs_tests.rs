use super::*;

#[test]
fn auth_response_matches_the_protocol_example() {
    assert_eq!(
        obs_auth_response(
            "supersecretpassword",
            "lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=",
            "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY="
        ),
        "1Ct943GAT+6YQUUX47Ia/ncufilbe6+oD6lY+5kaCu4="
    );
}

#[test]
fn text_frames_are_masked_with_the_right_length_header() {
    let mask = [1, 2, 3, 4];
    let short = ws_encode_text(b"hi", mask);
    assert_eq!(&short[..6], &[0x81, 0x82, 1, 2, 3, 4]);
    assert_eq!(&short[6..], &[b'h' ^ 1, b'i' ^ 2]);
    let medium = ws_encode_text(&[0u8; 300], mask);
    assert_eq!(&medium[..4], &[0x81, 0xFE, 0x01, 0x2C]);
    assert_eq!(medium.len(), 4 + 4 + 300);
}

#[test]
fn server_config_reads_port_and_password_only_when_auth_is_on() {
    let on = parse_obs_server_config(
        r#"{"server_enabled":true,"server_port":4460,"auth_required":true,"server_password":"abc"}"#,
    )
    .unwrap();
    assert!(on.enabled);
    assert_eq!(on.port, 4460);
    assert_eq!(on.password.as_deref(), Some("abc"));
    let off = parse_obs_server_config(
        r#"{"server_enabled":false,"auth_required":false,"server_password":"abc"}"#,
    )
    .unwrap();
    assert!(!off.enabled);
    assert_eq!(off.port, 4455);
    assert_eq!(off.password, None);
}

#[test]
fn batch_response_fills_the_snapshot() {
    let message = serde_json::json!({
        "op": 9,
        "d": {
            "requestId": "b1",
            "results": [
                {"requestType": "GetVersion", "requestStatus": {"result": true, "code": 100},
                 "responseData": {"obsVersion": "32.0.4"}},
                {"requestType": "GetRecordStatus", "requestStatus": {"result": true, "code": 100},
                 "responseData": {"outputActive": true, "outputPaused": false,
                                  "outputDuration": 754_000, "outputBytes": 512_000_000}},
                {"requestType": "GetStreamStatus", "requestStatus": {"result": true, "code": 100},
                 "responseData": {"outputActive": false, "outputCongestion": 0.0}},
                {"requestType": "GetStats", "requestStatus": {"result": true, "code": 100},
                 "responseData": {"cpuUsage": 3.5, "activeFps": 60.0, "availableDiskSpace": 120_000.0,
                                  "renderSkippedFrames": 2, "renderTotalFrames": 9000}},
                {"requestType": "GetCurrentProgramScene", "requestStatus": {"result": true, "code": 100},
                 "responseData": {"sceneName": "Game"}},
                {"requestType": "GetReplayBufferStatus", "requestStatus": {"result": false, "code": 604}},
                {"requestType": "GetVirtualCamStatus", "requestStatus": {"result": true, "code": 100},
                 "responseData": {"outputActive": false}}
            ]
        }
    });
    let snap = parse_obs_batch(&message);
    assert_eq!(snap.version, "32.0.4");
    assert!(snap.recording && !snap.record_paused && !snap.streaming);
    assert_eq!(snap.record_ms, 754_000);
    assert_eq!(snap.scene, "Game");
    assert_eq!(snap.replay_buffer, None);
    assert_eq!(snap.virtual_cam, Some(false));
    assert_eq!(snap.render_skipped, 2);
    assert_eq!(obs_duration_text(snap.record_ms), "12:34");
    assert_eq!(obs_duration_text(3_723_000), "1:02:03");
    assert_eq!(obs_bytes_text(snap.record_bytes), "512 MB");
    assert_eq!(obs_bytes_text(2_400_000_000), "2.4 GB");
}

#[test]
fn running_timers_advance_between_readings() {
    let taken = std::time::Instant::now()
        .checked_sub(std::time::Duration::from_secs(2))
        .expect("clock");
    let mut snap = ObsSnapshot {
        recording: true,
        record_ms: 10_000,
        streaming: false,
        stream_ms: 5_000,
        taken_at: Some(taken),
        ..ObsSnapshot::default()
    };
    assert!(snap.record_ms_now() >= 12_000);
    assert_eq!(snap.stream_ms_now(), 5_000);
    assert!(snap.is_ticking());
    snap.record_paused = true;
    assert_eq!(snap.record_ms_now(), 10_000);
    assert!(!snap.is_ticking());
}

#[test]
fn status_requests_ask_rare_values_only_now_and_then() {
    let first = obs_status_requests(0, false);
    assert!(first.contains(&"GetVersion"));
    assert!(first.contains(&"GetRecordDirectory"));
    assert!(first.contains(&"GetLastReplayBufferReplay"));

    let later = obs_status_requests(1, false);
    assert!(later.contains(&"GetRecordStatus"));
    assert!(!later.contains(&"GetVersion"));
    assert!(!later.contains(&"GetRecordDirectory"));
    assert!(!later.contains(&"GetLastReplayBufferReplay"));

    assert!(obs_status_requests(1, true).contains(&"GetLastReplayBufferReplay"));
    assert!(obs_status_requests(OBS_SLOW_EVERY, false).contains(&"GetVersion"));
}
