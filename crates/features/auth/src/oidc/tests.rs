use axum::extract::State;
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Json, Router};
use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use garde::Validate;
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use rcgen::{KeyPair, PKCS_ECDSA_P256_SHA256, PublicKeyData};
use serde_json::{Value, json};
use tanuki::clock::utc_now;
use tanuki::prelude::*;
use tokio::net::TcpListener;

use crate::oidc::settings::OidcSettings;
use crate::oidc::verifier::OidcVerifier;

const EMAIL: &str = "ada@example.org";

#[derive(Clone)]
struct Provider {
    issuer: String,
    key: Arc<KeyPair>,
    user_info: Option<Value>,
    moved: bool,
    keyless: bool,
}

impl Provider {
    async fn open(user_info: Option<Value>) -> Self {
        Self::serve(user_info, false, false).await
    }

    async fn serve(user_info: Option<Value>, moved: bool, keyless: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let issuer = format!("http://{}", listener.local_addr().unwrap());
        let provider = Self {
            issuer,
            key: Arc::new(KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap()),
            user_info,
            moved,
            keyless,
        };
        let router = Router::new()
            .route("/.well-known/openid-configuration", get(discovery))
            .route("/moved", get(document))
            .route("/keys", get(keys))
            .route("/userinfo", get(user_info_of))
            .with_state(provider.clone());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        provider
    }

    fn verifier(&self, trusting: bool) -> OidcVerifier {
        let settings = json!({
            "issuer": self.issuer, "audience": "tanuki", "trust_unverified_emails": trusting,
        });
        let settings: OidcSettings = serde_json::from_value(settings).unwrap();
        settings.validate().unwrap();
        OidcVerifier::new(settings).unwrap()
    }

    async fn sign_in(&self, trusting: bool, claims: Value) -> Result<String, String> {
        let mut token = json!({
            "iss": self.issuer, "aud": "tanuki", "sub": "ada", "exp": utc_now().timestamp() + 60,
        });
        token.as_object_mut().unwrap().extend(claims.as_object().unwrap().clone());

        let header = Header { kid: Some("key".to_owned()), ..Header::new(Algorithm::ES256) };
        let key = EncodingKey::from_ec_der(self.key.serialized_der());
        let token = encode(&header, &token, &key).unwrap();
        let identified = self.verifier(trusting).identify(&token).await;
        identified.map(|identity| identity.email.to_string()).map_err(|error| error.to_string())
    }
}

async fn discovery(provider: State<Provider>) -> Response {
    if provider.moved { Redirect::to("/moved").into_response() } else { document(provider).await }
}

async fn document(State(provider): State<Provider>) -> Response {
    let issuer = &provider.issuer;
    let mut document = json!({ "issuer": issuer, "jwks_uri": format!("{issuer}/keys") });

    if provider.user_info.is_some() {
        document["userinfo_endpoint"] = json!(format!("{issuer}/userinfo"));
    }

    Json(document).into_response()
}

async fn keys(State(provider): State<Provider>) -> Json<Value> {
    if provider.keyless {
        return Json(json!({ "keys": [] }));
    }

    let point = provider.key.der_bytes();
    let coordinate = |bytes: &[u8]| BASE64_URL_SAFE_NO_PAD.encode(bytes);
    let (x, y) = (coordinate(&point[1..33]), coordinate(&point[33..65]));
    let key = json!({ "kty": "EC", "crv": "P-256", "alg": "ES256", "kid": "key", "x": x, "y": y });
    Json(json!({ "keys": [key] }))
}

async fn user_info_of(State(provider): State<Provider>) -> Json<Value> {
    Json(provider.user_info.unwrap())
}

#[tokio::test]
async fn an_email_counts_once_the_provider_verified_it() {
    let provider = Provider::open(None).await;

    for verified in [json!(true), json!("true")] {
        let claims = json!({ "email": EMAIL, "email_verified": verified });
        assert_eq!(provider.sign_in(false, claims).await.as_deref(), Ok(EMAIL));
    }

    for (trusting, verified) in [(false, json!(false)), (true, json!(false)), (true, json!("false"))] {
        let claims = json!({ "email": EMAIL, "email_verified": verified });
        assert!(provider.sign_in(trusting, claims).await.unwrap_err().contains("isn't verified"));
    }

    let refused = provider.sign_in(false, json!({ "email": EMAIL })).await.unwrap_err();
    assert!(refused.contains("TANUKI_OIDC_TRUST_UNVERIFIED_EMAILS"), "{refused}");
    assert_eq!(provider.sign_in(true, json!({ "email": EMAIL })).await.as_deref(), Ok(EMAIL));
}

#[tokio::test]
async fn userinfo_settles_what_the_token_leaves_open() {
    let known = json!({ "sub": "ada", "email": EMAIL, "email_verified": true });
    let provider = Provider::open(Some(known)).await;
    assert_eq!(provider.sign_in(false, json!({ "email": EMAIL })).await.as_deref(), Ok(EMAIL));
    assert_eq!(provider.sign_in(false, json!({})).await.as_deref(), Ok(EMAIL));

    let provider = Provider::open(Some(json!({ "sub": "ada", "email": EMAIL }))).await;
    let refused = provider.sign_in(false, json!({ "email": EMAIL })).await.unwrap_err();
    assert!(refused.contains("TANUKI_OIDC_TRUST_UNVERIFIED_EMAILS"), "{refused}");
}

#[tokio::test]
async fn an_unusable_provider_is_not_described_to_the_caller() {
    let provider = Provider::serve(None, true, false).await;
    let refused = provider.sign_in(false, json!({ "email": EMAIL, "email_verified": true })).await;
    let refused = refused.unwrap_err();
    assert_eq!(refused, "the identity provider couldn't be reached; try again shortly");
}

#[tokio::test]
async fn a_provider_works_only_with_readable_keys() {
    assert!(Provider::open(None).await.verifier(false).is_answered().await);
    assert!(!Provider::serve(None, false, true).await.verifier(false).is_answered().await);
}

#[test]
fn an_issuer_is_reached_over_https_unless_it_is_local() {
    let accepted = |issuer: &str| {
        let settings = json!({ "issuer": issuer, "audience": "tanuki" });
        serde_json::from_value::<OidcSettings>(settings).unwrap().validate().is_ok()
    };

    for issuer in
        ["https://id.example.org/realm", "http://localhost:9000", "http://127.0.0.1", "http://[::1]:1"]
    {
        assert!(accepted(issuer), "{issuer}");
    }

    for issuer in [
        "http://id.example.org",
        "http://127.0.0.1.example.org",
        "https://ada:secret@id.example.org",
        "https://id.example.org/?tenant=1",
        "https://id.example.org/#top",
        "ftp://localhost",
        "id.example.org",
    ] {
        assert!(!accepted(issuer), "{issuer}");
    }
}
