# Cloudflare Access

Link the `tanuki-cloudflare-access` crate in your application's `main` and pass the plugin to `Tanuki::plugin`. Supply an [`AccessApplication`](src/schema.rs) with the Cloudflare team slug, protected hostname and application audience.

```rust
let audience = std::env::var("ACCESS_AUDIENCE").unwrap_or_default();
let application = AccessApplication::new("acme", "tanuki.example.com", &audience)?;
Tanuki::from_env()?.plugin(CloudflareAccess::new(application)).run().await
```

The plugin reads the `Cf-Access-Jwt-Assertion` header on the configured host and verifies the assertion against the team’s signing keys. Requests carrying both the assertion and an `Authorization` header are rejected.
