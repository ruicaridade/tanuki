from dataclasses import dataclass
from uuid import UUID

import httpx2

from tanuki.plugins.integrations.google_drive.auth import GoogleServiceAccount, GoogleTokens
from tanuki.plugins.integrations.google_drive.notifications import GooglePushVerifier
from tanuki.plugins.integrations.google_drive.schema import GoogleDriveCredential, GoogleDriveSettings
from tanuki.plugins.integrations.google_drive.workspace_events import GoogleWorkspaceClient

READ_SCOPE = "https://www.googleapis.com/auth/drive.readonly"
WRITE_SCOPE = "https://www.googleapis.com/auth/drive"


class GoogleClients:
    def __init__(self, http: httpx2.AsyncClient, tokens: GoogleTokens) -> None:
        self.http = http
        self.tokens = tokens

    def open(
        self, connection_id: UUID, credential: GoogleDriveCredential, settings: GoogleDriveSettings
    ) -> GoogleWorkspaceClient:
        account = GoogleServiceAccount(
            connection_id=connection_id,
            credential=credential,
            subject=settings.subject,
            scope=READ_SCOPE if settings.read_only else WRITE_SCOPE,
        )
        return GoogleWorkspaceClient(http=self.http, tokens=self.tokens, account=account)


@dataclass(frozen=True)
class GoogleDriveResources:
    clients: GoogleClients
    verifier: GooglePushVerifier
