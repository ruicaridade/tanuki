from datetime import datetime
from enum import StrEnum
from typing import Annotated, Literal

from pydantic import AwareDatetime, ConfigDict, Field, StringConstraints, TypeAdapter

from tanuki.schema.avatar import BotAvatar
from tanuki.schema.base import Schema
from tanuki.schema.bot import BotDisplayName, BotName

SlackRefreshToken = Annotated[
    str,
    StringConstraints(strip_whitespace=True, max_length=2048, pattern=r"^xoxe-[\w.-]+$"),
]
SlackTeamId = Annotated[str, StringConstraints(max_length=32, pattern=r"^[TE][A-Z0-9]+$")]
SlackChannelId = Annotated[str, StringConstraints(max_length=32, pattern=r"^[CDG][A-Z0-9]+$")]
SlackTimestamp = Annotated[str, StringConstraints(max_length=32, pattern=r"^\d+\.\d+$")]
SlackChallenge = Annotated[str, StringConstraints(max_length=128, pattern=r"^[A-Za-z0-9_-]+$")]


class SlackSchema(Schema):
    model_config = ConfigDict(extra="ignore")


class SlackAppStatus(StrEnum):
    PENDING = "pending"
    CREATED = "created"
    INSTALLED = "installed"
    OUTDATED = "outdated"
    FAILED = "failed"


USABLE_APP_STATUSES = frozenset({SlackAppStatus.INSTALLED, SlackAppStatus.OUTDATED})
INSTALLABLE_APP_STATUSES = frozenset({SlackAppStatus.CREATED, SlackAppStatus.OUTDATED})


class SlackWorkspaceCreate(Schema):
    refresh_token: SlackRefreshToken


class SlackWorkspaceDetail(Schema):
    model_config = ConfigDict(from_attributes=True)

    team_id: str
    user_id: str
    created_at: datetime
    updated_at: datetime


class SlackWorkspaceListItem(Schema):
    model_config = ConfigDict(from_attributes=True)

    team_id: str
    user_id: str
    created_at: datetime


class SlackAppCreate(Schema):
    team_id: SlackTeamId


class SlackBotAppCreate(Schema):
    bot: BotName
    team_id: SlackTeamId | None = None


class SlackAvatarPreviewCreate(Schema):
    display_name: BotDisplayName
    avatar: BotAvatar


class SlackAvatarPreview(Schema):
    channel_id: str
    thread_ts: str | None


class SlackAppDetail(Schema):
    team_id: str
    status: SlackAppStatus
    failure_reason: str | None
    app_id: str | None
    bot_user_id: str | None
    install_url: str | None
    updated_at: datetime


class SlackManifestDisplay(Schema):
    name: str
    description: str


class SlackManifestBotUser(Schema):
    display_name: str
    always_online: bool


class SlackManifestAppHome(Schema):
    messages_tab_enabled: bool
    messages_tab_read_only_enabled: bool


class SlackManifestFeatures(Schema):
    bot_user: SlackManifestBotUser
    app_home: SlackManifestAppHome


class SlackManifestScopes(Schema):
    bot: list[str]


class SlackManifestOauth(Schema):
    redirect_urls: list[str]
    scopes: SlackManifestScopes


class SlackManifestEvents(Schema):
    request_url: str
    bot_events: list[str]


class SlackManifestSettings(Schema):
    event_subscriptions: SlackManifestEvents
    org_deploy_enabled: bool
    socket_mode_enabled: bool
    token_rotation_enabled: bool


class SlackManifest(Schema):
    display_information: SlackManifestDisplay
    features: SlackManifestFeatures
    oauth_config: SlackManifestOauth
    settings: SlackManifestSettings


class SlackErrorItem(SlackSchema):
    message: str
    pointer: str | None = None


class SlackErrorDetail(SlackSchema):
    error: str
    errors: Annotated[list[SlackErrorItem], Field(default_factory=list)]


class SlackTokenRotation(SlackSchema):
    token: str
    refresh_token: str
    team_id: str
    user_id: str
    exp: int


class SlackAppCredentials(SlackSchema):
    client_id: str
    client_secret: str
    signing_secret: str


class SlackAppCreation(SlackSchema):
    app_id: str
    credentials: SlackAppCredentials


class SlackManifestUpdate(SlackSchema):
    permissions_updated: bool = False


class SlackTeam(SlackSchema):
    id: str
    name: str | None = None


class SlackInstallation(SlackSchema):
    access_token: str
    bot_user_id: str
    app_id: str
    team: SlackTeam


class SlackUrlVerification(SlackSchema):
    type: Literal["url_verification"]
    challenge: SlackChallenge


class SlackRevokedTokens(SlackSchema):
    oauth: Annotated[list[str], Field(default_factory=list)]
    bot: Annotated[list[str], Field(default_factory=list)]


class SlackFile(SlackSchema):
    id: str
    name: str | None = None
    title: str | None = None
    mimetype: str | None = None
    size: int | None = None
    mode: str | None = None
    file_access: str | None = None
    url_private: str | None = None
    url_private_download: str | None = None


class SlackFileInfo(SlackSchema):
    file: SlackFile


class SlackReactionItem(SlackSchema):
    type: str
    channel: str | None = None
    ts: str | None = None


class SlackEventBody(SlackSchema):
    type: str
    item: SlackReactionItem | None = None
    reaction: str | None = None
    event_ts: AwareDatetime | None = None
    tokens: SlackRevokedTokens | None = None
    subtype: str | None = None
    user: str | None = None
    bot_id: str | None = None
    text: str = ""
    ts: str | None = None
    thread_ts: str | None = None
    channel: str | None = None
    channel_type: str | None = None
    files: Annotated[list[SlackFile], Field(default_factory=list)]


class SlackEventCallback(SlackSchema):
    type: Literal["event_callback"]
    api_app_id: str
    team_id: str
    event_id: str
    event: SlackEventBody


class SlackAppRateLimited(SlackSchema):
    type: Literal["app_rate_limited"]
    api_app_id: str
    team_id: str


SlackEnvelope = Annotated[
    SlackUrlVerification | SlackEventCallback | SlackAppRateLimited,
    Field(discriminator="type"),
]
SLACK_ENVELOPE: TypeAdapter[SlackEnvelope] = TypeAdapter(SlackEnvelope)


class SlackChallengeDetail(Schema):
    challenge: str


class SlackPostedMessage(SlackSchema):
    ts: str


class SlackThreadMessage(SlackSchema):
    ts: str
    user: str | None = None
    bot_id: str | None = None
    text: str = ""


class SlackResponseMetadata(SlackSchema):
    next_cursor: str = ""


class SlackReplies(SlackSchema):
    messages: list[SlackThreadMessage]
    response_metadata: SlackResponseMetadata | None = None


class SlackThreadExcerpt(Schema):
    messages: list[SlackThreadMessage]
    omitted: int


class SlackMessageCreate(Schema):
    team_id: SlackTeamId | None = None
    channel_id: SlackChannelId
    thread_ts: SlackTimestamp | None = None
    text: Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=12000)]


class SlackFileCreate(Schema):
    path: Annotated[
        str,
        StringConstraints(strip_whitespace=True, min_length=1, max_length=1024, pattern=r"^[^\x00]*$"),
        Field(description="Path of the file in your workspace, relative to its root"),
    ]
    title: Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=255)] | None = (
        None
    )
    text: (
        Annotated[
            str,
            StringConstraints(strip_whitespace=True, min_length=1, max_length=12000),
            Field(description="A message posted with the file"),
        ]
        | None
    ) = None


class SlackFileSharedDetail(Schema):
    file_id: str
    name: str
    size: int
    channel_id: str
    thread_ts: str | None


class SlackUnsavedFile(Schema):
    number: int
    reason: str


class SlackUploadedFile(SlackSchema):
    id: str
    title: str | None = None


class SlackUploadedFiles(SlackSchema):
    files: list[SlackUploadedFile]


class SlackMessageQueued(Schema):
    team_id: str
    channel_id: str
    thread_ts: str | None


class SlackMemberProfile(SlackSchema):
    email: str | None = None


class SlackMember(SlackSchema):
    id: str
    is_bot: bool = False
    deleted: bool = False
    profile: SlackMemberProfile = SlackMemberProfile()


class SlackMemberDetail(SlackSchema):
    user: SlackMember
