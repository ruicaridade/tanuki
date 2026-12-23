import { Skeleton } from '@/components/ui/skeleton'
import { useRoute } from './navigation'
import { pagesFor, resolvePage } from './extensions/registry'
import { pageLayout, mainLayout, shellLayout, brandLayout } from './layout'
import mark from './mark.svg'

export const WorkspaceSkeleton = () => {
  const [route, item, action] = useRoute()
  const {
    page: { skeleton: Placeholder },
    props,
    layout,
  } = resolvePage(pagesFor(), route, { item, action })
  return (
    <div className={shellLayout}>
      <div className={brandLayout}>
        <img src={mark} alt="" width={36} height={36} /> Tanuki
      </div>
      <div className="col-start-2 col-end-4 flex items-center justify-end gap-1 border-b bg-card pr-4 md:gap-3 md:pr-6">
        <Skeleton className="size-9 lg:h-8 lg:w-44" />
        <Skeleton className="size-9 rounded-full" />
        <Skeleton className="size-9 rounded-full" />
      </div>
      <main className={mainLayout(layout)}>
        <div className={pageLayout(layout)}>{Placeholder && <Placeholder {...props} />}</div>
      </main>
      <div className="col-span-full border-t bg-card pb-[env(safe-area-inset-bottom)] md:hidden">
        <div className="flex h-15 items-center justify-around">
          {[1, 2, 3, 4].map((index) => (
            <Skeleton key={index} className="size-8" />
          ))}
        </div>
      </div>
    </div>
  )
}
