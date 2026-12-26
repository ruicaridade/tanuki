import { Skeleton } from '@/components/ui/skeleton'
import { pagesFor, resolvePage } from './extensions/registry'
import { Frame } from './Frame'
import { sidebarLayout } from './layout'
import mark from './mark.svg'
import { useRoute } from './navigation'

const widths = ['w-10', 'w-14', 'w-12', 'w-20', 'w-16']

export const WorkspaceSkeleton = () => {
  const [route, item, action] = useRoute()
  const { page, props, layout } = resolvePage(pagesFor(), route, { item, action })
  const { skeleton: Placeholder } = page
  return (
    <Frame
      page={page}
      layout={layout}
      nested={!!item}
      sidebar={
        <div className={sidebarLayout + ' max-md:hidden'}>
          <div className="flex h-13 items-center gap-2 pl-4 text-sm font-semibold">
            <img src={mark} alt="" width={20} height={20} />
            Tanuki
          </div>
          <div className="grid gap-px px-2">
            {widths.map((width) => (
              <div key={width} className="flex h-7 items-center gap-2.5 px-2">
                <Skeleton className="size-4" />
                <Skeleton className={'h-3 ' + width} />
              </div>
            ))}
          </div>
        </div>
      }
    >
      {Placeholder && <Placeholder {...props} />}
    </Frame>
  )
}
