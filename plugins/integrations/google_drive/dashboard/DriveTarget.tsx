import { Label } from '@/components/ui/label'
import { SelectItem } from '@/components/ui/select'
import { SelectField } from '@/ui/SelectField'
import { Input } from '@/components/ui/input'
import type { TriggerProps } from '@plugins/automation/workflows/dashboard/sdk'
import { DriveFolders } from './DriveFolders'
export const DriveTarget = ({ draft, update, bot }: TriggerProps) => {
  const target = draft.conditions.find((c) => c.field === 'folder_id' || c.field === 'file_id')
  const field = target?.field ?? 'folder_id'
  const change = (key: string, value: string) =>
    update({
      inConversation: false,
      conditions: [
        { field: key, operator: 'equals', value },
        ...draft.conditions.filter((c) => c !== target),
      ],
    })
  return (
    <>
      <Label>
        Watch
        <SelectField value={field} onValueChange={(value) => change(value, '')}>
          <SelectItem value="folder_id">Files in a folder</SelectItem>
          <SelectItem value="file_id">One file</SelectItem>
        </SelectField>
      </Label>
      <Label>
        {field === 'folder_id' ? 'Folder ID' : 'File ID'}
        <Input
          required
          value={String(target?.value ?? '')}
          onChange={(e) => change(field, e.target.value.trim())}
        />
      </Label>
      {field === 'folder_id' && bot?.connections.includes('google_drive') && (
        <DriveFolders key={bot.id} bot={bot} onSelect={(id) => change(field, id)} />
      )}
      <p>
        {field === 'folder_id' && 'Only files directly in this folder are watched. '}
        {draft.trigger.startsWith('google_drive.file.')
          ? 'By default, Tanuki checks every minute. The first check skips existing files.'
          : 'This trigger requires Google Workspace push on the connection.'}
      </p>
    </>
  )
}
