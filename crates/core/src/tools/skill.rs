use tanuki::prelude::*;
use tanuki::schema::skill::{
    BotSkillDelete, BotSkillDetail, BotSkillFileDelete, BotSkillFileDetail, BotSkillFileExport,
    BotSkillFileExportDetail, BotSkillFileImport, BotSkillFileRead, BotSkillFileWrite,
};

use crate::models::Skill;
use crate::services::bot_skill::{BotSkillService, read_text};

#[derive(Service)]
pub struct SkillTool {
    skills: Dep<BotSkillService>,
}

#[tools(external_write = false)]
impl SkillTool {
    #[tool(
        "List the skills people have written for you, with each one's files. Skills every bot has \
        aren't listed.",
        level = Edit
    )]
    async fn list_my_skills(&self, context: &ToolContext) -> Result<Vec<BotSkillDetail>> {
        Ok(self.skills.list(&context.bot).await?.into_iter().map(Skill::detail).collect())
    }

    #[tool("Show a text file from one of your own skills, to review or change it.", level = Edit)]
    async fn open_skill_file(
        &self,
        context: &ToolContext,
        request: BotSkillFileRead,
    ) -> Result<BotSkillFileDetail> {
        let file = self.skills.read_file(&context.bot, &request.skill, &request.path).await?;

        Ok(BotSkillFileDetail {
            text: read_text(&request.skill, &request.path, file.content)?,
            skill: request.skill.into_inner(),
            path: request.path.into_inner(),
            size: file.size,
        })
    }

    #[tool(
        "Write a text file in one of your own skills when someone asks you to learn or change how you do \
        something. A new skill starts with its SKILL.md. Writing a file replaces it, and changes reach \
        your skills from your next turn.",
        level = Edit
    )]
    async fn write_skill_file(
        &self,
        context: &ToolContext,
        request: BotSkillFileWrite,
    ) -> Result<BotSkillDetail> {
        let (skill, path, content) = (&request.skill, &request.path, request.text.as_bytes());
        let user_id = context.initiator_user_id;
        Ok(self.skills.write_file(&context.bot, skill, path, content, user_id, None).await?.detail())
    }

    #[tool(
        "Copy a file from your workspace into one of your own skills, such as a template someone \
        attached, so it becomes one of the skill's reference files.",
        level = Edit,
        requires_workspace
    )]
    async fn copy_file_to_skill(
        &self,
        context: &ToolContext,
        request: BotSkillFileImport,
    ) -> Result<BotSkillDetail> {
        let (skill, path, source) = (&request.skill, &request.path, &request.source);
        let (files, user_id) = (context.files()?, context.initiator_user_id);
        Ok(self.skills.import_file(&context.bot, skill, path, files, source, user_id).await?.detail())
    }

    #[tool(
        "Copy a file from one of your own skills into your workspace, such as a .docx template, to \
        work on a copy with your shell and file tools.",
        requires_workspace
    )]
    async fn copy_skill_file_to_workspace(
        &self,
        context: &ToolContext,
        request: BotSkillFileExport,
    ) -> Result<BotSkillFileExportDetail> {
        let (skill, path) = (&request.skill, &request.path);
        self.skills.export_file(&context.bot, skill, path, context.files()?, request.destination).await
    }

    #[tool("Delete a reference file from one of your own skills.", level = Edit)]
    async fn delete_skill_file(
        &self,
        context: &ToolContext,
        request: BotSkillFileDelete,
    ) -> Result<BotSkillDetail> {
        let (skill, path, user_id) = (&request.skill, &request.path, context.initiator_user_id);
        Ok(self.skills.delete_file(&context.bot, skill, path, user_id).await?.detail())
    }

    #[tool("Delete one of your own skills with all its files.", level = Edit)]
    async fn delete_skill(
        &self,
        context: &ToolContext,
        request: BotSkillDelete,
    ) -> Result<Vec<BotSkillDetail>> {
        self.skills.delete(&context.bot, &request.skill, context.initiator_user_id).await?;
        self.list_my_skills(context).await
    }
}
