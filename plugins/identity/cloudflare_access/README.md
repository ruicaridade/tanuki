# Cloudflare Access

List `cloudflare_access` in `TANUKI_PLUGINS` and describe the Access application:

| Variable | Value |
| --- | --- |
| `TANUKI_CLOUDFLARE_ACCESS_TEAM` | The team's slug, as in `acme` for `acme.cloudflareaccess.com` |
| `TANUKI_CLOUDFLARE_ACCESS_HOSTNAME` | The protected hostname |
| `TANUKI_CLOUDFLARE_ACCESS_AUDIENCE` | The application's audience tag |

The plugin reads the `Cf-Access-Jwt-Assertion` header on the configured host and verifies the assertion against the team’s signing keys. Requests carrying both the assertion and an `Authorization` header are rejected.
