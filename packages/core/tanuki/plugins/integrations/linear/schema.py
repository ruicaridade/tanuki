from enum import StrEnum
from typing import Annotated
from uuid import UUID

from pydantic import BaseModel, ConfigDict, Field, SecretStr, StringConstraints
from pydantic.alias_generators import to_camel

from tanuki.schema.base import Schema

PLUGIN_NAME = "linear"

TeamKey = Annotated[
    str,
    StringConstraints(pattern=r"^[A-Za-z0-9_]{1,10}$", to_upper=True),
    Field(description="A Linear team key, as ENG"),
]
IssueReference = Annotated[
    str,
    StringConstraints(min_length=1, max_length=64),
    Field(description="The issue's identifier, as ENG-123"),
]
LABELS = "Label names; write Group/Label for a label in a group whose name another label shares"
LabelName = Annotated[str, StringConstraints(min_length=1, max_length=161)]
Email = Annotated[str, StringConstraints(strip_whitespace=True, min_length=3, max_length=320)]
StateName = Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=80)]


class LinearCredential(Schema):
    client_secret: Annotated[SecretStr, Field(description="The Linear OAuth app's client secret")]


class LinearSettings(Schema):
    client_id: Annotated[
        str,
        Field(
            min_length=1,
            description="The Linear OAuth app's client ID. Each connection needs its own app: Linear revokes "
            "an app's tokens when they're requested with different scopes, and a connection that shares one "
            "is unavailable",
        ),
    ]
    read_only: Annotated[
        bool, Field(description="Only read Linear; turn off to let bots create and update issues and comment")
    ] = True


class LinearBotSettings(Schema):
    teams: Annotated[
        list[TeamKey] | None,
        Field(description="Team keys this bot may write to; omit to allow every team the app can reach"),
    ] = None


class LinearPriority(StrEnum):
    NONE = "none"
    URGENT = "urgent"
    HIGH = "high"
    MEDIUM = "medium"
    LOW = "low"


PRIORITY_VALUES = {
    LinearPriority.NONE: 0,
    LinearPriority.URGENT: 1,
    LinearPriority.HIGH: 2,
    LinearPriority.MEDIUM: 3,
    LinearPriority.LOW: 4,
}


class LinearIssueCreate(Schema):
    team: TeamKey
    title: Annotated[str, StringConstraints(min_length=1, max_length=255)]
    description: Annotated[str | None, Field(max_length=100_000, description="Markdown")] = None
    priority: LinearPriority | None = None
    assignee_email: Email | None = None
    state: Annotated[StateName | None, Field(description="Workflow state name, as Todo")] = None
    labels: Annotated[list[LabelName], Field(default_factory=list, max_length=20, description=LABELS)]


class LinearIssuePatch(Schema):
    issue: IssueReference
    title: Annotated[str | None, StringConstraints(min_length=1, max_length=255)] = None
    description: Annotated[
        str | None, Field(max_length=100_000, description="Markdown; replaces the description")
    ] = None
    priority: LinearPriority | None = None
    assignee_email: Annotated[Email | None, Field(description="Pass null to unassign the issue")] = None
    state: Annotated[StateName | None, Field(description="Workflow state name, as Done")] = None
    labels: Annotated[
        list[LabelName] | None, Field(max_length=20, description=f"{LABELS}; replaces every label")
    ] = None

    def unassigns(self) -> bool:
        return "assignee_email" in self.model_fields_set and self.assignee_email is None

    def changed(self) -> list[str]:
        return sorted(
            name
            for name in self.model_fields_set - {"issue"}
            if getattr(self, name) is not None or name == "assignee_email"
        )


class LinearCommentCreate(Schema):
    issue: IssueReference
    body: Annotated[str, StringConstraints(min_length=1, max_length=100_000), Field(description="Markdown")]


class LinearIssueDetail(Schema):
    id: str
    identifier: str
    title: str
    url: str
    team: str


class LinearCommentDetail(Schema):
    id: str
    url: str
    issue: str


class LinearAuthor(Schema):
    name: str
    icon_url: str | None


class LinearTokenGrant(BaseModel):
    model_config = ConfigDict(frozen=True, extra="ignore")

    access_token: SecretStr
    expires_in: int


class LinearPayload(BaseModel):
    model_config = ConfigDict(frozen=True, extra="ignore", alias_generator=to_camel, validate_by_name=True)


class LinearErrorDetails(LinearPayload):
    code: str | None = None


class LinearGraphqlError(LinearPayload):
    message: str
    extensions: LinearErrorDetails = LinearErrorDetails()


class LinearEnvelope[Data: LinearPayload](LinearPayload):
    data: Data | None = None
    errors: Annotated[list[LinearGraphqlError], Field(default_factory=list)]


class LinearNodes[Node: LinearPayload](LinearPayload):
    nodes: list[Node]


class LinearTeamParent(LinearPayload):
    id: str
    parent: LinearTeamParent | None = None


class LinearTeam(LinearPayload):
    id: str
    key: str
    parent: LinearTeamParent | None = None

    def lineage(self) -> list[str]:
        ids = [self.id]
        cursor = self.parent

        while cursor is not None:
            ids.append(cursor.id)
            cursor = cursor.parent

        return ids


class LinearIssue(LinearPayload):
    id: str
    identifier: str
    title: str
    url: str
    team: LinearTeam


class LinearState(LinearPayload):
    id: str


class LinearUser(LinearPayload):
    id: str


class LinearLabelGroup(LinearPayload):
    name: str


class LinearLabel(LinearPayload):
    id: str
    name: str
    team: LinearTeam | None = None
    parent: LinearLabelGroup | None = None

    def qualified_name(self) -> str:
        return self.name if self.parent is None else f"{self.parent.name}/{self.name}"


class LinearComment(LinearPayload):
    id: str
    url: str


class LinearTeamsData(LinearPayload):
    teams: LinearNodes[LinearTeam]


class LinearIssueData(LinearPayload):
    issue: LinearIssue


class LinearStatesData(LinearPayload):
    workflow_states: LinearNodes[LinearState]


class LinearUsersData(LinearPayload):
    users: LinearNodes[LinearUser]


class LinearLabelsData(LinearPayload):
    issue_labels: LinearNodes[LinearLabel]


class LinearIssueResult(LinearPayload):
    success: bool
    issue: LinearIssue | None = None


class LinearCommentResult(LinearPayload):
    success: bool
    comment: LinearComment | None = None


class LinearIssueCreateData(LinearPayload):
    issue_create: LinearIssueResult


class LinearIssueUpdateData(LinearPayload):
    issue_update: LinearIssueResult


class LinearCommentCreateData(LinearPayload):
    comment_create: LinearCommentResult


class LinearOauthError(BaseModel):
    model_config = ConfigDict(frozen=True, extra="ignore")

    error: str
    error_description: str | None = None


class LinearIssueCreateInput(LinearPayload):
    id: UUID | None
    team_id: str
    title: str
    description: str | None = None
    priority: int | None = None
    assignee_id: str | None = None
    state_id: str | None = None
    label_ids: list[str] | None = None
    create_as_user: str
    display_icon_url: str | None = None


class LinearIssueUpdateInput(LinearPayload):
    title: str | None = None
    description: str | None = None
    priority: int | None = None
    assignee_id: str | None = None
    state_id: str | None = None
    label_ids: list[str] | None = None


class LinearCommentCreateInput(LinearPayload):
    id: UUID | None
    issue_id: str
    body: str
    create_as_user: str
    display_icon_url: str | None = None
