from datetime import datetime
from enum import StrEnum
from typing import Annotated, Self
from uuid import UUID

from cryptography.hazmat.primitives.serialization import load_pem_private_key
from pydantic import (
    AfterValidator,
    BaseModel,
    ConfigDict,
    Field,
    SecretStr,
    StringConstraints,
    model_validator,
)

from tanuki.schema.base import Schema

PLUGIN_NAME = "github"
QUALIFIED_PREFIXES = ("refs/", "heads/", "/")
BRANCH_FORBIDDEN = ("..", "//", "@{")

GithubOwner = Annotated[
    str,
    StringConstraints(pattern=r"^[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})$"),
    Field(description="Organization or user the GitHub App is installed on"),
]
GithubRepositoryName = Annotated[
    str,
    StringConstraints(pattern=r"^[A-Za-z0-9._-]{1,100}$"),
    Field(description="Repository name within the connection's owner, as tanuki for owner/tanuki"),
]


def _unqualified(branch: str) -> str:
    if branch.startswith(QUALIFIED_PREFIXES) or any(part in branch for part in BRANCH_FORBIDDEN):
        raise ValueError("use an unqualified branch name, as scout/fix-login")

    if branch.endswith(("/", ".")) or any(
        part.startswith(".") or part.endswith(".lock") for part in branch.split("/")
    ):
        raise ValueError("use an unqualified branch name, as scout/fix-login")

    return branch


GithubBranch = Annotated[
    str,
    StringConstraints(pattern=r"^[A-Za-z0-9._/-]{1,200}$"),
    AfterValidator(_unqualified),
    Field(description="Unqualified branch name, as scout/fix-login"),
]
GithubNumber = Annotated[int, Field(ge=1, description="Issue or pull request number")]
GithubPath = Annotated[
    str,
    StringConstraints(pattern=r"^[^/\x00][^\x00]{0,999}$"),
    Field(description="File path relative to the repository root"),
]
GithubText = Annotated[str, StringConstraints(min_length=1, max_length=65000)]


def _signing_key(key: SecretStr) -> SecretStr:
    try:
        load_pem_private_key(data=key.get_secret_value().encode(), password=None)
    except (ValueError, TypeError) as error:
        raise ValueError("must be the App's PEM private key") from error

    return key


class GithubCredential(Schema):
    app_id: Annotated[int, Field(ge=1)]
    private_key: Annotated[SecretStr, AfterValidator(_signing_key)]
    slug: str | None = None
    webhook_secret: SecretStr | None = None
    client_id: str | None = None
    client_secret: SecretStr | None = None


class GithubConnectionSettings(Schema):
    owner: GithubOwner
    bot_id: Annotated[
        UUID,
        Field(
            description="Id of the bot this GitHub App belongs to; an App is one bot's identity, "
            "so no other bot may use this connection"
        ),
    ]


class GithubBotSettings(Schema):
    approvals: Annotated[bool, Field(description="Let the bot approve pull requests")] = False
    draft_only: Annotated[bool, Field(description="Open every pull request as a draft")] = True
    branch_prefix: Annotated[
        str | None,
        StringConstraints(pattern=r"^[A-Za-z0-9._-][A-Za-z0-9._/-]{0,99}/$"),
        Field(description="Branches the bot may push to start with this; defaults to '<bot name>/'"),
    ] = None
    repositories: Annotated[
        list[GithubRepositoryName] | None,
        Field(description="Repositories the bot may use; omit for every repository the app is installed on"),
    ] = None


class GithubPayload(BaseModel):
    model_config = ConfigDict(frozen=True, extra="ignore")


class GithubAccount(GithubPayload):
    login: str


class GithubInstallation(GithubPayload):
    id: int
    account: GithubAccount | None = None


class GithubAccessToken(GithubPayload):
    token: SecretStr
    expires_at: datetime


class GithubAppConversion(GithubPayload):
    id: int
    slug: str
    pem: SecretStr
    webhook_secret: SecretStr | None = None
    client_id: str | None = None
    client_secret: SecretStr | None = None
    owner: GithubAccount
    html_url: str


class GithubRepository(GithubPayload):
    default_branch: str
    html_url: str


class GithubObject(GithubPayload):
    sha: str


class GithubReference(GithubPayload):
    object: GithubObject


class GithubPullRequest(GithubPayload):
    number: int
    html_url: str
    draft: bool = False


class GithubReview(GithubPayload):
    id: int
    html_url: str
    state: str


class GithubComment(GithubPayload):
    id: int
    html_url: str


class GithubGraphqlError(GithubPayload):
    message: str


class GithubCommitOid(GithubPayload):
    oid: str
    url: str


class GithubCreatedCommit(GithubPayload):
    commit: GithubCommitOid


class GithubCommitData(GithubPayload):
    create_commit_on_branch: Annotated[GithubCreatedCommit | None, Field(alias="createCommitOnBranch")] = None


class GithubCommitResponse(GithubPayload):
    data: GithubCommitData | None = None
    errors: list[GithubGraphqlError] = Field(default_factory=list)


class GithubFileAddition(Schema):
    path: str
    contents: str


class GithubFileDeletion(Schema):
    path: str


class GithubFileChanges(Schema):
    additions: list[GithubFileAddition]
    deletions: list[GithubFileDeletion]


class GithubCommitMessage(Schema):
    headline: str
    body: str


class GithubCommittableBranch(Schema):
    repository_name_with_owner: Annotated[str, Field(serialization_alias="repositoryNameWithOwner")]
    branch_name: Annotated[str, Field(serialization_alias="branchName")]


class GithubCommitInput(Schema):
    branch: GithubCommittableBranch
    message: GithubCommitMessage
    expected_head_oid: Annotated[str, Field(serialization_alias="expectedHeadOid")]
    file_changes: Annotated[GithubFileChanges, Field(serialization_alias="fileChanges")]


class GithubCommitVariables(Schema):
    input: GithubCommitInput


class GithubCommitRequest(Schema):
    query: str
    variables: GithubCommitVariables


class GithubReferenceCreate(Schema):
    ref: str
    sha: str


class GithubPullRequestCreate(Schema):
    title: str
    body: str
    head: str
    base: str
    draft: bool


class GithubReviewEvent(StrEnum):
    COMMENT = "COMMENT"
    REQUEST_CHANGES = "REQUEST_CHANGES"
    APPROVE = "APPROVE"


class GithubReviewSide(StrEnum):
    LEFT = "LEFT"
    RIGHT = "RIGHT"


class GithubReviewComment(Schema):
    path: GithubPath
    line: Annotated[int, Field(ge=1, description="Line in the file the comment applies to")]
    side: Annotated[
        GithubReviewSide, Field(description="RIGHT for the new version, LEFT for the old one")
    ] = GithubReviewSide.RIGHT
    body: GithubText


class GithubReviewCreate(Schema):
    commit_id: str
    event: GithubReviewEvent
    body: str
    comments: list[GithubReviewComment]


class GithubCommentCreate(Schema):
    body: str


class GithubTokenPermissions(Schema):
    contents: str | None = None
    metadata: str | None = None
    issues: str | None = None
    pull_requests: str | None = None
    checks: str | None = None
    actions: str | None = None
    statuses: str | None = None


class GithubTokenRequest(Schema):
    repositories: list[str] | None = None
    permissions: GithubTokenPermissions


class GithubManifestHook(Schema):
    url: str
    active: bool


class GithubManifest(Schema):
    name: str
    url: str
    description: str
    hook_attributes: GithubManifestHook
    redirect_url: str
    public: bool
    default_permissions: dict[str, str]
    default_events: list[str]


class GithubSetupState(Schema):
    bot_id: UUID
    owner: str
    user_id: UUID


class GithubAppSetupDetail(Schema):
    form_url: str
    manifest: GithubManifest


class GithubCloneRequest(Schema):
    repository: GithubRepositoryName
    branch: Annotated[
        GithubBranch | None,
        Field(
            description="Branch to clone, such as one of yours you already committed to; "
            "defaults to the repository's default branch"
        ),
    ] = None


class GithubCloneDetail(Schema):
    command: str
    directory: Annotated[
        str,
        Field(description="Directory the command clones into; pass it to github_commit_changes"),
    ]


class GithubCommitChanges(Schema):
    repository: GithubRepositoryName
    branch: Annotated[
        GithubBranch, Field(description="Branch to commit to; must start with your branch prefix")
    ]
    message: Annotated[
        str, StringConstraints(min_length=1, max_length=5000), Field(description="Commit message")
    ]
    directory: Annotated[
        str,
        StringConstraints(min_length=1, max_length=500),
        Field(
            description="Workspace directory holding your copy of the repository, as "
            "github_prepare_clone returned it, relative to your workspace"
        ),
    ]
    files: Annotated[
        list[GithubPath],
        Field(
            default_factory=list,
            max_length=500,
            description="Changed or added files to commit, relative to the repository root",
        ),
    ]
    deletions: Annotated[
        list[GithubPath],
        Field(
            default_factory=list,
            max_length=500,
            description="Files to delete, relative to the repository root",
        ),
    ]


class GithubCheckoutCommit(Schema):
    base: str
    oid: str


class GithubCheckoutCommits(Schema):
    by_branch: dict[str, GithubCheckoutCommit] = Field(default_factory=dict)


class GithubCommitDetail(Schema):
    repository: str
    branch: str
    sha: str
    url: str


class GithubPullRequestOpen(Schema):
    repository: GithubRepositoryName
    head: Annotated[GithubBranch, Field(description="Your branch with the changes")]
    base: Annotated[
        GithubBranch | None, Field(description="Branch to merge into; defaults to the default branch")
    ] = None
    title: Annotated[str, StringConstraints(min_length=1, max_length=256)]
    body: Annotated[str, StringConstraints(max_length=65000)] = ""
    draft: Annotated[bool, Field(description="Open as a draft")] = True


class GithubPullRequestDetail(Schema):
    repository: str
    number: int
    url: str
    draft: bool


class GithubPullRequestReview(Schema):
    repository: GithubRepositoryName
    number: GithubNumber
    commit: Annotated[
        str,
        StringConstraints(pattern=r"^[0-9a-f]{40}$"),
        Field(
            description="SHA of the pull request head commit you reviewed; comments and approval apply to it"
        ),
    ]
    event: Annotated[
        GithubReviewEvent,
        Field(description="COMMENT, REQUEST_CHANGES, or APPROVE when you're allowed to approve"),
    ]
    body: Annotated[
        str,
        StringConstraints(max_length=65000),
        Field(description="Review summary; required for COMMENT and REQUEST_CHANGES"),
    ] = ""
    comments: Annotated[
        list[GithubReviewComment],
        Field(default_factory=list, max_length=100, description="Inline comments on the diff"),
    ]

    @model_validator(mode="after")
    def _summarised(self) -> Self:
        if self.event is not GithubReviewEvent.APPROVE and not self.body.strip():
            raise ValueError("COMMENT and REQUEST_CHANGES reviews need a summary in body")

        return self


class GithubReviewDetail(Schema):
    repository: str
    number: int
    url: str
    state: str


class GithubCommentPost(Schema):
    repository: GithubRepositoryName
    number: GithubNumber
    body: GithubText


class GithubCommentDetail(Schema):
    repository: str
    number: int
    url: str
