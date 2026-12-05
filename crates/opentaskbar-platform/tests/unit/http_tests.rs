use super::*;

#[test]
fn parse_url_handles_ports_schemes_and_root_resources() {
    assert_eq!(
        parse_url("https://example.com/api/v1?q=1"),
        Some(("example.com".into(), 443, true, "/api/v1?q=1".into()))
    );
    assert_eq!(
        parse_url("https://example.com:8443"),
        Some(("example.com".into(), 8443, true, "/".into()))
    );
    assert_eq!(
        parse_url("http://127.0.0.1:9010/battery"),
        Some(("127.0.0.1".into(), 9010, false, "/battery".into()))
    );
    assert_eq!(parse_url("not-a-url"), None);
    assert_eq!(parse_url("https://"), None);
}

#[test]
fn cfg_keeps_each_caller_policy_explicit() {
    let mut cfg = HttpCfg::new("OpenTaskbar/1.0");
    cfg.timeouts = [2_000, 2_000, 3_000, 4_000];
    cfg.max_response_bytes = Some(256 * 1024);
    assert_eq!(cfg.proxy, Proxy::Automatic);
    assert_eq!(cfg.timeouts[3], 4_000);
    assert_eq!(cfg.max_response_bytes, Some(262_144));
    let mut other = HttpCfg::download();
    other.proxy = Proxy::Default;
    assert_eq!(other.proxy, Proxy::Default);
    assert_eq!(other.port, 443);
}
