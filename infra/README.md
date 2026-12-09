# Tanuki infrastructure

`make infra` deploys the shared AWS resources: the event archive bucket, the image repository, and
the role and policy Tanuki itself runs as.

## Bot roles

A bot acts as itself in AWS. The `aws` plugin maps a bot to an IAM role, assumes it once per turn and
hands the credentials to the bot's shell commands. Tanuki never creates or edits IAM, so each bot's
role is yours to create, under the `/tanuki-bot/` path that Tanuki's policy allows it to assume.
Deploy with `--context botRolePath=/your-path/` to use another path.

A bot's role trusts Tanuki's role alone and only for its own bot, which Tanuki names as the source
identity of every session:

```json
{
  "Version": "2012-10-17",
  "Statement": [
    {
      "Effect": "Allow",
      "Principal": { "AWS": "<TanukiRoleArn>" },
      "Action": ["sts:AssumeRole", "sts:SetSourceIdentity", "sts:TagSession"],
      "Condition": { "StringEquals": { "sts:SourceIdentity": "<bot handle>" } }
    }
  ]
}
```

CloudTrail then shows the bot behind every call. Tanuki also tags each session with `tanuki:bot`,
`tanuki:bot_id`, `tanuki:session` and, when a person started the turn, `tanuki:initiator`.

Only Tanuki administrators may map a bot to a role, with
`PUT /plugins/aws/bots/<name>/role` and `DELETE /plugins/aws/bots/<name>/role`.
