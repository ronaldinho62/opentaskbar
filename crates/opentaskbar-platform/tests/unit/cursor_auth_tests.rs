use super::*;

#[test]
fn token_path_uses_the_shared_secrets_folder() {
    assert_eq!(
        opentaskbar_core::paths::secrets_dir().join("cursor-auth.bin"),
        opentaskbar_core::paths::shared_app_data_dir()
            .join("secrets")
            .join("cursor-auth.bin")
    );
    assert!(FILE_OVERRIDE.get().is_none());
}

#[test]
fn dpapi_constants_match_reference_cursor_auth_service() {
    assert_eq!(ENTROPY, b"OpenTaskbar.CursorAuth.v1");
    assert_eq!(MAX_FILE_BYTES, 1 << 16);
}

#[test]
fn tmp_name_matches_reference_guid_n_convention() {
    let path = Path::new("secrets").join("cursor-auth.bin");
    let tmp = tmp_path(&path);
    let name = tmp.file_name().unwrap().to_str().unwrap();
    let suffix = name.strip_prefix("cursor-auth.bin.").unwrap();
    let token = suffix.strip_suffix(".tmp").unwrap();
    assert_eq!(token.len(), 32);
    assert!(
        token
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    );
    assert_ne!(tmp_path(&path), tmp, "each write needs its own GUID temp");
}

#[test]
fn token_json_keeps_the_reference_payload_shape() {
    assert_eq!(
        token_json("acc", Some("ref")),
        r#"{"accessToken":"acc","refreshToken":"ref"}"#
    );
    assert_eq!(token_json("acc", None), r#"{"accessToken":"acc"}"#);
    assert_eq!(token_json("acc", Some("  ")), r#"{"accessToken":"acc"}"#);
}

#[test]
fn pkce_challenge_matches_rfc7636_vector() {
    // RFC 7636 Appendix B test vector.
    let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
    assert_eq!(
        pkce_challenge(verifier),
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    );
}

#[test]
fn sha256_known_vectors() {
    assert_eq!(
        base64url(&sha256(b"")),
        "47DEQpj8HBSa-_TImW-5JCeuQeRkm5NMpJWZG3hSuFU"
    );
    assert_eq!(
        base64url(&sha256(b"abc")),
        "ungWv48Bz-pBQUDeXa4iI7ADYaOWF3qctBD_YfIAFa0"
    );
}

#[test]
fn base64url_roundtrip() {
    for data in [b"".as_slice(), b"f", b"fo", b"foo", b"foob", b"foobar"] {
        let enc = base64url(data);
        assert_eq!(decode_base64url(&enc).unwrap(), data);
    }
}

#[test]
fn token_payload_json_and_plain() {
    let (a, r) = parse_token_payload(r#"{"accessToken":"acc","refreshToken":"ref"}"#);
    assert_eq!(a.as_deref(), Some("acc"));
    assert_eq!(r.as_deref(), Some("ref"));
    let (a, r) = parse_token_payload("  legacy-token  ");
    assert_eq!(a.as_deref(), Some("legacy-token"));
    assert!(r.is_none());
}

#[test]
fn refresh_response_rotation_and_logout() {
    let r = parse_refresh_response(r#"{"access_token":"new","refresh_token":"rotated"}"#, "old");
    assert_eq!(r.access_token.as_deref(), Some("new"));
    assert_eq!(r.refresh_token.as_deref(), Some("rotated"));
    assert!(!r.session_expired);
    let r = parse_refresh_response(r#"{"shouldLogout":true}"#, "old");
    assert!(r.session_expired);
    let r = parse_refresh_response("not json", "old");
    assert_eq!(r.refresh_token.as_deref(), Some("old"));
}

#[test]
fn sign_in_start_builds_pkce_url() {
    let s = sign_in_start();
    assert!(s.login_url.contains("loginDeepControl"));
    assert!(s.login_url.contains("mode=login"));
    assert_eq!(s.challenge, pkce_challenge(&s.verifier));
}

#[test]
fn jwt_expiry_detection() {
    // {"exp":1000000000} (year 2001) encoded as a JWT payload.
    let jwt = format!("hdr.{} .sig", base64url(br#"{"exp":1000000000}"#)).replace(" .", ".");
    assert!(is_expiring_soon(&jwt));
    assert!(!is_expiring_soon("not-a-jwt"));
}

#[test]
fn requests_go_through_the_in_process_http_core() {
    // A closed loopback port makes the request fail immediately. The point
    // of the test is that the request is attempted by the in-process core,
    // not by a child process whose argv could expose a token.
    let mut cfg = crate::http::HttpCfg::new("OpenTaskbar");
    cfg.port = 1;
    cfg.timeouts = [100, 100, 100, 100];
    cfg.max_response_bytes = Some(1024);
    let before = IN_PROCESS_REQUESTS.load(Ordering::Relaxed);
    let _ = winhttp_request_with(&cfg, "GET", "127.0.0.1", "/", &[], None);
    assert_eq!(IN_PROCESS_REQUESTS.load(Ordering::Relaxed), before + 1);
}

#[test]
fn pkce_verifier_is_32_csprng_bytes_base64url() {
    let first = sign_in_start();
    let second = sign_in_start();
    // 32 bytes -> 43 unpadded base64url characters.
    assert_eq!(first.verifier.len(), 43);
    assert!(
        first
            .verifier
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    );
    assert_ne!(first.verifier, second.verifier);
    assert_ne!(first.uuid, second.uuid);
    assert_eq!(first.uuid.len(), 36);
    assert!(first.uuid.contains("-4"));
    assert_eq!(first.challenge, pkce_challenge(&first.verifier));
    // The CSPRNG itself yields distinct, non-degenerate buffers.
    let a = random_bytes::<32>().unwrap();
    let b = random_bytes::<32>().unwrap();
    assert_ne!(a, b);
    assert!(a.iter().any(|byte| *byte != 0));
}

#[test]
fn token_json_roundtrips_control_characters() {
    let access = "acc\\one\r\ntwo\tthree\u{0001}\"quoted\"";
    let refresh = "ref\\x\r\ny\u{0002}\"q\"";
    let json = token_json(access, Some(refresh));
    assert!(json.contains("\\\\"));
    assert!(json.contains("\\r"));
    assert!(json.contains("\\n"));
    assert!(json.contains("\\t"));
    let (a, r) = parse_token_payload(&json);
    assert_eq!(a.as_deref(), Some(access));
    assert_eq!(r.as_deref(), Some(refresh));
    let json = token_json(access, Some("   "));
    assert!(!json.contains("refreshToken"));
    let (a, r) = parse_token_payload(&json);
    assert_eq!(a.as_deref(), Some(access));
    assert!(r.is_none());
}

#[test]
fn https_url_split_keeps_query_and_host() {
    let url = poll_url("uuid-1", "verifier-X");
    let (host, path) = split_https_url(&url).unwrap();
    assert_eq!(host, "api2.cursor.sh");
    assert_eq!(path, "/auth/poll?uuid=uuid-1&verifier=verifier-X");
    assert_eq!(split_https_url("https://api2.cursor.sh").unwrap().1, "/");
    assert!(split_https_url("http://api2.cursor.sh/x").is_none());
}
