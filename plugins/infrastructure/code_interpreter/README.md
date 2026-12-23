# Code Interpreter

Build the server with the `code-interpreter` feature, list `code_interpreter` in `TANUKI_PLUGINS` and set `TANUKI_CODE_INTERPRETER_WORKFLOW_CODE=true` to run workflow code steps on Amazon Bedrock AgentCore Code Interpreter. Without that variable, workflow code stays off. Core needs AWS credentials that may use the interpreter. Bot workspaces are configured on the [worker](../../../crates/worker/README.md) instead.

Each code step gets a fresh sandbox, which is stopped afterwards. The default interpreter is `aws.codeinterpreter.v1`, which has no internet access. See [settings](src/settings.rs) for the other variables.

To choose the network or the time limit, register the plugin in your own `main`:

```rust
tanuki.plugin(CodeInterpreter::new(CodeInterpreterOptions {
    location: Location::Internet,
    workflow_code: Some(true),
    workflow_timeout_seconds: 120,
})?)
```

| Location | Where the code runs |
| --- | --- |
| `Offline` | The interpreter in `TANUKI_CODE_INTERPRETER_IDENTIFIER` |
| `Internet` | A public interpreter named `TANUKI_CODE_INTERPRETER_PUBLIC_NAME`, which Core finds or creates when it starts |
| `Runtime { arn }` | An offline interpreter behind your own AgentCore Runtime |
