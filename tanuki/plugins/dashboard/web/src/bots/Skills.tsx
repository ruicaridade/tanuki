import { Card } from '@/components/ui/card'
import { useQuery } from '@tanstack/react-query'
import { botPath, request, type Bot } from '../api'
import { Notice } from '../ui/Notice'
type Skill = { name: string; description: string; files: { path: string }[] }
export const Skills = ({ bot }: { bot: Bot }) => {
  const { data, error } = useQuery({
    queryKey: ['skills', bot.id],
    queryFn: () => request<Skill[]>(botPath(bot) + '/skills'),
  })
  if (!data) {
    return <Notice error={error} loading />
  }
  return data.length ? (
    <div className="grid gap-3">
      {data.map((skill) => (
        <Card className="p-4" key={skill.name}>
          <details>
            <summary>{skill.name}</summary>
            <p className="my-3">{skill.description}</p>
            {skill.files.map((file) => (
              <p key={file.path} className="text-muted-foreground">
                {file.path}
              </p>
            ))}
          </details>
        </Card>
      ))}
    </div>
  ) : (
    <Notice>No custom skills yet. Ask {bot.display_name} to save a repeatable task as a skill.</Notice>
  )
}
