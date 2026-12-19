from tanuki.errors.base import HttpError, TanukiError


class SentryRequestError(TanukiError):
    def __init__(self, status_code: int | None, detail: str) -> None:
        super().__init__(detail if status_code is None else f"Sentry answered {status_code}: {detail}")
        self.status_code = status_code


class SentryIssueUnavailableError(TanukiError):
    def __init__(self, issue: str) -> None:
        super().__init__(f"this bot can't see a Sentry issue {issue!r}; search for issues to find one")
        self.issue = issue


class SentryProjectNotAllowedError(TanukiError):
    def __init__(self, project: str) -> None:
        super().__init__(f"this bot can't see Sentry project {project!r}; call list_sentry_projects")
        self.project = project


class InvalidWebhookError(HttpError):
    status_code = 400
    detail = "Invalid Sentry webhook"
