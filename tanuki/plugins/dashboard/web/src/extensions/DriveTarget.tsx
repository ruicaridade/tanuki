import { Label } from '@/components/ui/label'
import { NativeSelect } from '@/components/ui/native-select'
import { Input } from '@/components/ui/input'
import type { TriggerProps } from './registry'
export const DriveTarget = ({ draft, update }: TriggerProps) => {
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
        <NativeSelect value={field} onChange={(e) => change(e.target.value, '')}>
          <option value="folder_id">Files in a folder</option>
          <option value="file_id">One file</option>
        </NativeSelect>
      </Label>
      <Label>
        {field === 'folder_id' ? 'Folder ID' : 'File ID'}
        <Input
          required
          value={String(target?.value ?? '')}
          onChange={(e) => change(field, e.target.value.trim())}
        />
      </Label>
      <p>Use the ID from the Google Drive link. Folder triggers apply to direct children only.</p>
    </>
  )
}
