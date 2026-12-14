import { CodeXml, Eye, Pencil } from 'lucide-react'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'

type Props = {
  label: string
  mode: string
  onChange: (mode: string) => void
}

export const MarkdownTabs = ({ label, mode, onChange }: Props) => (
  <Tabs value={mode} onValueChange={onChange}>
    <TabsList aria-label={label}>
      <TabsTrigger value="write">
        <Pencil /> Write
      </TabsTrigger>
      <TabsTrigger value="preview">
        <Eye /> Preview
      </TabsTrigger>
      <TabsTrigger value="source">
        <CodeXml /> Source
      </TabsTrigger>
    </TabsList>
  </Tabs>
)
