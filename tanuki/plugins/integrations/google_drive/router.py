from fastapi import APIRouter

from tanuki.plugins.integrations.google_drive.plugin import folders_router

router = APIRouter(prefix="/google_drive")
router.include_router(folders_router)
