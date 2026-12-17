# Code Interpreter

Install `tanuki[code-interpreter]` and enable `code_interpreter` to run bot workspaces on Amazon Bedrock AgentCore Code Interpreter. Configure AWS access for the worker. The default interpreter is `aws.codeinterpreter.v1`.

Workflow code steps are disabled by default. Set `TANUKI_CODE_INTERPRETER_WORKFLOW_CODE=true` to allow them. To configure network access and the workflow timeout in the application, register [CodeInterpreterPlugin](plugin.py) directly.
