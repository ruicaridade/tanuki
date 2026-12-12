export const readSkillFile = async (file: File) => {
  if (!/\.(md|markdown)$/i.test(file.name)) {
    throw new Error('Choose a Markdown file ending in .md or .markdown.')
  }
  const { maxBytes, validateManifest } = await import('./skillDocument')
  if (file.size > maxBytes) {
    throw new Error('Choose a Markdown file up to 5 MB.')
  }
  const bytes = await file.arrayBuffer()
  let text: string
  try {
    text = new TextDecoder('utf-8', { fatal: true }).decode(bytes)
  } catch {
    throw new Error('Save the Markdown file as UTF-8 and try again.')
  }
  const { name, description, when, disabled, body } = validateManifest(text)
  return {
    name,
    description: [description.trim(), when?.trim()].filter(Boolean).join(' '),
    disabled,
    instructions: body.trim(),
    manifest: new Blob([text], { type: 'text/markdown' }),
  }
}
