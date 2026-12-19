# Cloudflare Access

Install `tanuki[cloudflare-access]` and register `CloudflareAccessPlugin(application=...)`. Supply an [AccessApplication](schema.py) with the Cloudflare team slug, protected hostname and application audience.

The plugin reads the `Cf-Access-Jwt-Assertion` header on the configured host and verifies the assertion against the team’s signing keys. Requests carrying both the assertion and an `Authorization` header are rejected.
