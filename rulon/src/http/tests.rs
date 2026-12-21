use rstest::rstest;

use super::*;

#[rstest]
#[case::configured_name(Some("pfc200:8080"), None, true)]
#[case::same_origin(Some("pfc200"), Some("https://pfc200"), true)]
#[case::ipv4(Some("10.20.1.5:8080"), Some("http://10.20.1.5:8080"), true)]
#[case::ipv6_with_port(Some("[::1]:8080"), None, true)]
#[case::ipv6(Some("[::1]"), None, true)]
#[case::foreign_host(Some("evil.example:8080"), None, false)]
#[case::foreign_origin(Some("pfc200:8080"), Some("http://evil.example"), false)]
#[case::other_port(Some("pfc200:8080"), Some("http://pfc200:9000"), false)]
#[case::opaque_origin(Some("pfc200:8080"), Some("null"), false)]
#[case::missing_host(None, None, false)]
fn access_depends_on_host_and_origin(
    #[case] host: Option<&str>,
    #[case] origin: Option<&str>,
    #[case] expected: bool,
) {
    let allowed_hosts = ["pfc200".to_owned()];
    let mut headers = HeaderMap::new();
    if let Some(host) = host {
        headers.insert(header::HOST, host.parse().unwrap());
    }
    if let Some(origin) = origin {
        headers.insert(header::ORIGIN, origin.parse().unwrap());
    }

    let result = is_allowed(&headers, &allowed_hosts);

    assert_eq!(result, expected);
}
