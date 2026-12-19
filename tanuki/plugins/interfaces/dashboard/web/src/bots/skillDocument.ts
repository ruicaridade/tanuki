import { isScalar, parseDocument } from 'yaml'
import { z } from 'zod/mini'

export const manifestPath = 'SKILL.md'
export const maxBytes = 5 * 1024 * 1024
const metadata = z.object({
  name: z.string(),
  description: z.string(),
  when_to_use: z.optional(z.string()),
  'disable-model-invocation': z.optional(z.string()),
})

export const manifestHeader = (text: string) => {
  const match = /^(?:\uFEFF)?---[ \t]*(?:\r\n?|\n)[\s\S]*?^---[ \t]*(?:\r\n?|\n|$)/m.exec(text)
  return match?.index === 0 ? match[0] : ''
}

export const parseHeader = (prefix: string) => {
  if (!prefix) {
    throw new Error(
      'Start the file with a YAML header between two --- lines, including name and description.',
    )
  }
  const offset = prefix.indexOf('---') + 3
  const header = prefix.slice(offset, prefix.lastIndexOf('---'))
  const document = parseDocument(header, { schema: 'failsafe' })
  if (document.errors[0]) {
    throw new Error('Check the YAML header. ' + document.errors[0].message)
  }
  const result = metadata.safeParse(document.toJS())
  if (!result.success) {
    throw new Error('Include a name and description in the YAML header.')
  }
  const { name, description, when_to_use } = result.data
  return {
    name,
    description,
    when: when_to_use,
    disabled: result.data['disable-model-invocation']?.toLowerCase() === 'true',
    update(field: 'name' | 'description' | 'when_to_use', value: string) {
      const node = document.get(field, true)
      if (!isScalar(node) || !node.range) {
        throw new Error('Use the Source tab to edit this YAML field.')
      }
      const start = offset + node.range[0]
      const end = offset + node.range[1]
      const newline = prefix.slice(start, end).match(/(?:\r\n?|\n)$/)?.[0] ?? ''
      return prefix.slice(0, start) + JSON.stringify(value) + newline + prefix.slice(end)
    },
  }
}

export const validateManifest = (text: string, existing?: string) => {
  const prefix = manifestHeader(text)
  const skill = parseHeader(prefix)
  const body = text.slice(prefix.length)
  if (existing && skill.name !== existing) {
    throw new Error('Keep the skill name as “' + existing + '” to edit this file.')
  }
  if (skill.name.length > 64 || !/^[a-z0-9]+(-[a-z0-9]+)*$/.test(skill.name)) {
    throw new Error('Use up to 64 lowercase letters, numbers and single hyphens for the skill name.')
  }
  if (!skill.description.trim()) {
    throw new Error('Add a description of when to use this skill.')
  }
  if (!body.trim()) {
    throw new Error('Add instructions for the bot.')
  }
  return { ...skill, body }
}
