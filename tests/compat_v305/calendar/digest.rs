// Existing V3.0.5 compatibility cases. See LICENSE for attribution.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_utf8_usernames_and_rejects_invalid_header_values() {
        let mut utf8 = challenge(&[r#"Digest realm="wps", nonce="fresh", charset=UTF-8"#])
            .unwrap()
            .unwrap();
        let header = utf8
            .authorization("用户+1", "secret", "PROPFIND", "/dav", "")
            .unwrap();
        assert!(header.starts_with("Digest username*=UTF-8''%E7%94%A8%E6%88%B7%2B1,"));
        assert_eq!(
            utf8.authorization("user\r\nInjected: field", "secret", "PROPFIND", "/dav", ""),
            Err(ChallengeError::Malformed)
        );

        let mut legacy = challenge(&[r#"Digest realm="wps", nonce="fresh""#])
            .unwrap()
            .unwrap();
        assert_eq!(
            legacy.authorization("用户", "secret", "PROPFIND", "/dav", ""),
            Err(ChallengeError::Unsupported)
        );
    }

    #[test]
    fn selects_the_strongest_digest_from_combined_and_separate_headers() {
        let headers = [
            r#"Basic realm="Digest, Basic", dIgEsT REALM = "wps, \"日历\"", Nonce="legacy", QOP="auth""#,
            r#"Bearer token, Digest realm="work", nonce="strong", algorithm=sha-256, stale=TRUE, qop="future, AUTH", Basic realm="other""#,
        ];
        let selected = challenge(&headers).unwrap().unwrap();
        assert_eq!(selected.nonce(), "strong");
        assert!(selected.is_stale());
        assert_eq!(selected.0.algorithm.algo, AlgorithmType::SHA2_256);
        assert_eq!(selected.0.qop, Some(vec![Qop::AUTH]));
        let fallback = challenge(&headers[..1]).unwrap().unwrap();
        assert_eq!(fallback.0.realm, "wps, \"日历\"");
        assert_eq!(fallback.0.algorithm.algo, AlgorithmType::MD5);
        assert!(offers_basic(&headers));
        assert!(!offers_basic(&[r#"Bearer realm="example, Basic realm""#]));
    }

    #[test]
    fn distinguishes_no_digest_from_malformed_or_unsupported_digest() {
        assert!(challenge(&[r#"Basic realm="example""#]).unwrap().is_none());
        for header in [
            r#"Digest realm="example""#,
            r#"Digest realm="example", nonce="two", Nonce="duplicate""#,
            r#"Digest realm="example", nonce="not closed"#,
        ] {
            assert!(matches!(
                challenge(&[header]),
                Err(ChallengeError::Malformed)
            ));
        }
        for header in [
            r#"Digest realm="example", nonce="one", algorithm=unknown"#,
            r#"Digest realm="example", nonce="one", qop="future""#,
        ] {
            assert!(matches!(
                challenge(&[header]),
                Err(ChallengeError::Unsupported)
            ));
        }
    }

    #[test]
    fn matches_the_rfc_7616_md5_and_sha256_examples() {
        for (algorithm, response) in [
            ("MD5", "8ca523f5e9506fed4657c9700eebdbec"),
            (
                "SHA-256",
                "753927fa0e85d155564e2e272a28d1802ca10daf4496794697cf8db5856cb6c1",
            ),
        ] {
            let value = format!(
                r#"Digest realm="http-auth@example.org", qop="auth", algorithm={algorithm}, nonce="7ypf/xlj9XXwfDPEoM4URrv/xwf94BcCAzFZH4GiTo0v", opaque="FQhe/qaU925kfnzjCev0ciny7QMkPqMAFRtzCUYo5tdS""#
            );
            let mut selected = challenge(&[&value]).unwrap().unwrap();
            let mut context = AuthContext::new("Mufasa", "Circle of Life", "/dir/index.html");
            context.set_custom_cnonce("f2/wE4q74E6zIJEtWaHKaf5wv/H5QzzpXusqGemxURZJ");
            let answer = selected.0.respond(&context).unwrap();
            assert_eq!(answer.response, response);
        }
    }

    #[test]
    fn authorization_uses_the_dav_method_query_and_xml_body() {
        let headers =
            [r#"Digest realm="test", nonce="fresh", qop="auth-int", algorithm=SHA-256-sess"#];
        let mut selected = challenge(&headers).unwrap().unwrap();
        let header = selected
            .authorization("test-user", "secret", "PROPFIND", "/dav?a=b", "<xml/>")
            .unwrap();
        let answer = digest_auth::AuthorizationHeader::parse(&header).unwrap();
        assert_eq!(answer.uri, "/dav?a=b");
        assert_eq!(answer.qop, Some(Qop::AUTH_INT));
        let hash = |value: &str| {
            ring::digest::digest(&ring::digest::SHA256, value.as_bytes())
                .as_ref()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        };
        let cnonce = answer.cnonce.unwrap();
        let ha1 = hash(&format!("{}:fresh:{cnonce}", hash("test-user:test:secret")));
        let ha2 = hash(&format!("PROPFIND:/dav?a=b:{}", hash("<xml/>")));
        assert_eq!(
            answer.response,
            hash(&format!("{ha1}:fresh:00000001:{cnonce}:auth-int:{ha2}"))
        );
    }
}
