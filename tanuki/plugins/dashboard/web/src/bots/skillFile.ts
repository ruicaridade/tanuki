import { z } from 'zod/mini'

const maxBytes = 5 * 1024 * 1024
const metadata = z.object({
  name: z.string().check(z.maxLength(64), z.regex(/^[a-z0-9]+(-[a-z0-9]+)*$/)),
  description: z.string().check(z.trim(), z.minLength(1)),
  when_to_use: z.optional(z.string().check(z.trim())),
  'disable-model-invocation': z.optional(z.string()),
})

export const readSkillFile = async (file: File) => {
  if (!/\.(md|markdown)$/i.test(file.name)) {
    throw new Error('Choose a Markdown file ending in .md or .markdown.')
  }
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
  const lines = text.split(/\r\n?|\n/)
  const end = lines.indexOf('---', 1)
  if (lines[0] !== '---' || end < 1) {
    throw new Error(
      'Start the file with a YAML header between two --- lines, including name and description.',
    )
  }
  const { parseDocument } = await import('yaml')
  const header = parseDocument(lines.slice(1, end).join('\n'), { schema: 'failsafe' })
  if (header.errors[0]) {
    throw new Error('Check the YAML header. ' + header.errors[0].message)
  }
  const result = metadata.safeParse(header.toJS())
  if (!result.success) {
    throw new Error(
      'Include a name of up to 64 lowercase letters, numbers and single hyphens, and a description of when to use the skill.',
    )
  }
  const instructions = lines
    .slice(end + 1)
    .join('\n')
    .trim()
  if (!instructions) {
    throw new Error('Add the instructions below the closing --- line.')
  }
  const { name, description, when_to_use } = result.data
  return {
    name,
    description: [description, when_to_use].filter(Boolean).join(' '),
    disabled: result.data['disable-model-invocation']?.toLowerCase() === 'true',
    instructions,
    manifest: new Blob([text], { type: 'text/markdown' }),
  }
}
