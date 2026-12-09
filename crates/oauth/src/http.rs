//! Where every HTTP client in the workspace starts, so TLS trust is decided
//! in one place.

/// A `reqwest` client builder that trusts the bundled public roots
/// (webpki-roots) and, only in builds with the `test-ca` feature, the CA in
/// `NEVERLIGHT_MAIL_TEST_CA_PEM`. `just test-stalwart` uses that for its
/// throwaway server's certificate. Shipped builds never enable the feature.
pub fn http_client_builder() -> reqwest::ClientBuilder {
    trust_test_ca(reqwest::Client::builder())
}

#[cfg(not(feature = "test-ca"))]
fn trust_test_ca(builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    builder
}

#[cfg(feature = "test-ca")]
fn trust_test_ca(builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    let Ok(pem) = std::env::var("NEVERLIGHT_MAIL_TEST_CA_PEM") else {
        return builder;
    };
    match reqwest::Certificate::from_pem(pem.as_bytes()) {
        Ok(ca) => builder.add_root_certificate(ca),
        Err(e) => {
            log::error!("NEVERLIGHT_MAIL_TEST_CA_PEM is not a PEM certificate: {e}");
            builder
        }
    }
}
