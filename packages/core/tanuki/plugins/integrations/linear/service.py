from collections.abc import Sequence
from uuid import UUID

import httpx2
from pydantic import JsonValue, TypeAdapter, ValidationError

from tanuki.lib.failures import WriteFailures
from tanuki.plugin.turn import ResourceFact
from tanuki.plugins.integrations.linear.errors import (
    LinearAmbiguousLabelError,
    LinearApiError,
    LinearLookupError,
    LinearRefusedError,
    LinearUnavailableError,
)
from tanuki.plugins.integrations.linear.schema import (
    PRIORITY_VALUES,
    LinearAuthor,
    LinearCommentCreate,
    LinearCommentCreateData,
    LinearCommentCreateInput,
    LinearCommentDetail,
    LinearEnvelope,
    LinearIssue,
    LinearIssueCreate,
    LinearIssueCreateData,
    LinearIssueCreateInput,
    LinearIssueData,
    LinearIssueDetail,
    LinearIssuePatch,
    LinearIssueUpdateData,
    LinearIssueUpdateInput,
    LinearLabel,
    LinearLabelsData,
    LinearPayload,
    LinearPriority,
    LinearStatesData,
    LinearTeam,
    LinearTeamsData,
    LinearUsersData,
)
from tanuki.plugins.integrations.linear.tokens import LinearAccess

FAILURES = WriteFailures(
    uncertain=LinearApiError, unavailable=LinearUnavailableError, refused=LinearRefusedError
)
RATE_LIMITED = "RATELIMITED"
GRAPHQL_URL = "https://api.linear.app/graphql"
UNASSIGN = "assigneeId"
JSON_OBJECT = TypeAdapter(dict[str, JsonValue])
TEAM_FIELDS = "id key parent { id parent { id parent { id parent { id } } } }"
ISSUE_FIELDS = f"id identifier title url team {{ {TEAM_FIELDS} }}"
TEAM_QUERY = (
    f"query Team($key: String!) {{ teams(filter: {{key: {{eq: $key}}}}) {{ nodes {{ {TEAM_FIELDS} }} }} }}"
)
ISSUE_QUERY = f"query Issue($id: String!) {{ issue(id: $id) {{ {ISSUE_FIELDS} }} }}"
STATE_QUERY = (
    "query States($team: ID!, $name: String!) { workflowStates(filter: "
    "{team: {id: {eq: $team}}, name: {eqIgnoreCase: $name}}) { nodes { id } } }"
)
USER_QUERY = (
    "query Users($email: String!) { users(filter: {email: {eqIgnoreCase: $email}}) { nodes { id } } }"
)
LABEL_QUERY = (
    "query Labels($names: [String!]!, $teams: [ID!]!) { issueLabels(first: 250, filter: "
    "{name: {in: $names}, or: [{team: {null: true}}, {team: {id: {in: $teams}}}]}) "
    "{ nodes { id name team { id key } parent { name } } } }"
)
CREATE_ISSUE = (
    "mutation IssueCreate($input: IssueCreateInput!) "
    f"{{ issueCreate(input: $input) {{ success issue {{ {ISSUE_FIELDS} }} }} }}"
)
UPDATE_ISSUE = (
    "mutation IssueUpdate($id: String!, $input: IssueUpdateInput!) "
    f"{{ issueUpdate(id: $id, input: $input) {{ success issue {{ {ISSUE_FIELDS} }} }} }}"
)
CREATE_COMMENT = (
    "mutation CommentCreate($input: CommentCreateInput!) "
    "{ commentCreate(input: $input) { success comment { id url } } }"
)


class LinearGraphqlIssues:
    def __init__(self, *, client: httpx2.AsyncClient, access: LinearAccess) -> None:
        self.client = client
        self.access = access
        self.resolved: dict[str, LinearIssue] = {}

    async def create_issue(
        self, draft: LinearIssueCreate, author: LinearAuthor, operation_id: UUID | None
    ) -> LinearIssueDetail:
        team = await self._team(key=draft.team)

        found = await self._execute(
            query=CREATE_ISSUE,
            variables={
                "input": _dump(
                    payload=LinearIssueCreateInput(
                        id=operation_id,
                        team_id=team.id,
                        title=draft.title,
                        description=draft.description,
                        priority=_priority(priority=draft.priority),
                        assignee_id=await self._assignee(email=draft.assignee_email),
                        state_id=await self._state(team=team, name=draft.state),
                        label_ids=await self._labels(team=team, names=draft.labels) if draft.labels else None,
                        create_as_user=author.name,
                        display_icon_url=author.icon_url,
                    )
                )
            },
            envelope=LinearEnvelope[LinearIssueCreateData],
        )

        return _issue_detail(
            issue=_succeeded(issue=found.issue_create.issue, success=found.issue_create.success)
        )

    async def update_issue(self, changes: LinearIssuePatch) -> LinearIssueDetail:
        issue = self.resolved[changes.issue]

        if not changes.changed():
            return _issue_detail(issue=issue)

        found = await self._execute(
            query=UPDATE_ISSUE,
            variables={
                "id": issue.id,
                "input": {
                    **_dump(
                        payload=LinearIssueUpdateInput(
                            title=changes.title,
                            description=changes.description,
                            priority=_priority(priority=changes.priority),
                            assignee_id=await self._assignee(email=changes.assignee_email),
                            state_id=await self._state(team=issue.team, name=changes.state),
                            label_ids=None
                            if changes.labels is None
                            else await self._labels(team=issue.team, names=changes.labels),
                        )
                    ),
                    **({UNASSIGN: None} if changes.unassigns() else {}),
                },
            },
            envelope=LinearEnvelope[LinearIssueUpdateData],
        )

        return _issue_detail(
            issue=_succeeded(issue=found.issue_update.issue, success=found.issue_update.success)
        )

    async def comment(
        self, draft: LinearCommentCreate, author: LinearAuthor, operation_id: UUID | None
    ) -> LinearCommentDetail:
        issue = self.resolved[draft.issue]

        found = await self._execute(
            query=CREATE_COMMENT,
            variables={
                "input": _dump(
                    payload=LinearCommentCreateInput(
                        id=operation_id,
                        issue_id=issue.id,
                        body=draft.body,
                        create_as_user=author.name,
                        display_icon_url=author.icon_url,
                    )
                )
            },
            envelope=LinearEnvelope[LinearCommentCreateData],
        )
        comment = found.comment_create.comment

        if not found.comment_create.success or comment is None:
            raise LinearApiError(reason="Linear didn't create the comment")

        return LinearCommentDetail(id=comment.id, url=comment.url, issue=issue.identifier)

    async def _team(self, key: str) -> LinearTeam:
        found = await self._execute(
            query=TEAM_QUERY, variables={"key": key}, envelope=LinearEnvelope[LinearTeamsData]
        )

        if not found.teams.nodes:
            raise LinearLookupError(kind="team", value=key)

        return found.teams.nodes[0]

    async def issue_team(self, reference: str) -> ResourceFact:
        found = await self._execute(
            query=ISSUE_QUERY, variables={"id": reference}, envelope=LinearEnvelope[LinearIssueData]
        )
        self.resolved[found.issue.id] = found.issue
        return ResourceFact(identity=found.issue.id, scope=found.issue.team.key.upper())

    async def _assignee(self, email: str | None) -> str | None:
        if email is None:
            return None

        found = await self._execute(
            query=USER_QUERY, variables={"email": email}, envelope=LinearEnvelope[LinearUsersData]
        )

        if not found.users.nodes:
            raise LinearLookupError(kind="user with email", value=email)

        return found.users.nodes[0].id

    async def _state(self, team: LinearTeam, name: str | None) -> str | None:
        if name is None:
            return None

        found = await self._execute(
            query=STATE_QUERY,
            variables={"team": team.id, "name": name},
            envelope=LinearEnvelope[LinearStatesData],
        )

        if not found.workflow_states.nodes:
            raise LinearLookupError(kind=f"workflow state in team {team.key}", value=name)

        return found.workflow_states.nodes[0].id

    async def _labels(self, team: LinearTeam, names: Sequence[str]) -> list[str]:
        wanted = list(dict.fromkeys(names))
        lineage = team.lineage()
        searched: list[JsonValue] = [
            *sorted({part for name in wanted for part in (name, name.rpartition("/")[2])})
        ]
        found = await self._execute(
            query=LABEL_QUERY,
            variables={"names": searched, "teams": list(lineage)},
            envelope=LinearEnvelope[LinearLabelsData],
        )
        usable = [
            label for label in found.issue_labels.nodes if label.team is None or label.team.id in lineage
        ]

        return [_label(team=team, lineage=lineage, labels=usable, name=name) for name in wanted]

    async def _execute[Data: LinearPayload](
        self, query: str, variables: dict[str, JsonValue], envelope: type[LinearEnvelope[Data]]
    ) -> Data:
        response = await self._post(query=query, variables=variables)

        try:
            parsed = envelope.model_validate_json(response.content)
        except ValidationError as error:
            raise FAILURES.answered(response=response)(reason=f"HTTP {response.status_code}") from error

        if parsed.errors:
            limited = any(problem.extensions.code == RATE_LIMITED for problem in parsed.errors)
            failure = LinearUnavailableError if limited else FAILURES.answered(response=response)
            raise failure(reason="; ".join(problem.message for problem in parsed.errors))

        if parsed.data is None:
            raise LinearApiError(reason=f"HTTP {response.status_code} with no data")

        return parsed.data

    async def _post(self, query: str, variables: dict[str, JsonValue]) -> httpx2.Response:
        token = await self.access.token()
        response = await self._send(query=query, variables=variables, token=token.get_secret_value())

        if response.status_code != httpx2.codes.UNAUTHORIZED:
            return response

        self.access.forget(token=token)
        token = await self.access.token()
        return await self._send(query=query, variables=variables, token=token.get_secret_value())

    async def _send(self, query: str, variables: dict[str, JsonValue], token: str) -> httpx2.Response:
        try:
            return await self.client.post(
                GRAPHQL_URL,
                json={"query": query, "variables": variables},
                headers={"Authorization": f"Bearer {token}"},
            )
        except httpx2.HTTPError as error:
            raise FAILURES.unanswered(error=error)(
                reason=f"couldn't reach Linear ({type(error).__name__})"
            ) from error


def _dump(payload: LinearPayload) -> dict[str, JsonValue]:
    return JSON_OBJECT.validate_python(payload.model_dump(mode="json", by_alias=True, exclude_none=True))


def _priority(priority: LinearPriority | None) -> int | None:
    return None if priority is None else PRIORITY_VALUES[priority]


def _succeeded(issue: LinearIssue | None, success: bool) -> LinearIssue:
    if not success or issue is None:
        raise LinearApiError(reason="Linear didn't save the issue")

    return issue


def _label(team: LinearTeam, lineage: Sequence[str], labels: Sequence[LinearLabel], name: str) -> str:
    matches = [label for label in labels if label.parent is not None and label.qualified_name() == name] or [
        label for label in labels if label.name == name
    ]

    if not matches:
        raise LinearLookupError(kind=f"label in team {team.key}", value=name)

    closest = min(_distance(lineage=lineage, label=label) for label in matches)
    nearest = [label for label in matches if _distance(lineage=lineage, label=label) == closest]

    if len(nearest) > 1:
        raise LinearAmbiguousLabelError(
            name=name, choices=sorted(label.qualified_name() for label in nearest)
        )

    return nearest[0].id


def _distance(lineage: Sequence[str], label: LinearLabel) -> int:
    return len(lineage) if label.team is None else lineage.index(label.team.id)


def _issue_detail(issue: LinearIssue) -> LinearIssueDetail:
    return LinearIssueDetail(
        id=issue.id, identifier=issue.identifier, title=issue.title, url=issue.url, team=issue.team.key
    )
