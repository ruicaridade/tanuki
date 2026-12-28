import { Badge } from '@/components/ui/badge'
import { PropertyGroup } from '@/ui/Properties'
import { label } from '../api'
import type { Template } from './templates'

const Names = ({ names }: { names: string[] }) => (
  <div className="flex flex-wrap gap-1.5">
    {names.map((name) => (
      <Badge key={name} variant="secondary">
        {label(name.replaceAll('-', ' '))}
      </Badge>
    ))}
  </div>
)

export const TemplateContents = ({ template }: { template: Template }) => (
  <>
    {template.skills.length > 0 && (
      <PropertyGroup title="Skills it gets">
        <Names names={template.skills} />
      </PropertyGroup>
    )}
    {template.allowed.length > 0 && (
      <PropertyGroup title="Tools it may use">
        <Names names={template.allowed} />
      </PropertyGroup>
    )}
  </>
)
