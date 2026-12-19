export const feedLayout = 'gap-0 divide-y py-0 shadow-xs [&>button]:self-start'
export const filtersLayout =
  'flex items-center gap-1 overflow-x-auto rounded-t-xl bg-sidebar px-2 py-2 sm:px-4'
export const rowLayout =
  'relative grid grid-cols-[2.25rem_minmax(0,1fr)_1rem] items-center gap-x-3 gap-y-3 px-4 py-4 @xl:gap-y-1 text-xs text-muted-foreground @xl:grid-cols-[2.25rem_minmax(0,1fr)_7rem_8rem_1rem] @xl:px-5 @4xl:grid-cols-[2.25rem_minmax(0,1fr)_7rem_24rem_8rem_1rem] @4xl:gap-x-4'
export const identityLayout =
  'grid items-center data-[event-only=true]:@xl:col-end-[-3] data-[event-only=true]:@xl:col-start-2 gap-0.5 [&>*]:truncate @5xl:grid-cols-[minmax(0,1fr)_minmax(0,1.2fr)] @5xl:gap-4'
export const statusLayout =
  'col-start-1 col-end-3 row-start-2 justify-self-start rounded-full @xl:col-start-3 @xl:col-end-4 @xl:row-start-1'
export const statsLayout =
  'col-span-full row-start-3 flex flex-wrap items-center gap-x-3 gap-y-1 tabular-nums empty:hidden @max-xl:border-t @max-xl:pt-3 @xl:col-start-2 @xl:row-start-2 @4xl:col-start-4 @4xl:col-end-5 @4xl:row-start-1 @4xl:grid @4xl:grid-cols-[3.5rem_minmax(0,1fr)_5.75rem_5.5rem]'
export const timeLayout =
  'col-start-2 col-end-[-1] row-start-2 tabular-nums data-[event-only=false]:justify-self-end @xl:col-start-[-3] @xl:col-end-[-2] @xl:row-start-1 @xl:justify-self-end'
export const chevronLayout = 'col-start-[-2] row-start-1'

export const activityFilters =
  'flex flex-wrap items-center gap-2 sm:gap-3 max-sm:[&>*]:h-11 max-sm:[&_input]:h-11 max-sm:[&_input]:text-base max-sm:[&>button[data-size=default]]:h-11 max-sm:[&_button]:px-2.5 max-sm:[&_button]:gap-1'
export const turnSearch = 'basis-full sm:basis-0 sm:max-w-sm'
export const botFilter = 'flex-1 sm:max-w-52'
export const periodFilter = 'w-35 shrink-0 sm:w-44'
export const usageMetrics =
  'grid max-sm:divide-y max-sm:rounded-xl max-sm:border max-sm:bg-card sm:grid-cols-2 sm:gap-3 lg:grid-cols-4'
export const usageMetric =
  'grid min-w-0 gap-2 p-4 sm:rounded-xl sm:border sm:bg-card sm:shadow-xs max-sm:[&:not(:first-child)]:grid-cols-[1fr_auto] max-sm:[&:not(:first-child)]:items-center max-sm:[&:not(:first-child)]:gap-y-1 max-sm:[&:not(:first-child)]:py-3'
export const mobileBreakdown =
  'col-span-full grid grid-cols-[0.8fr_1.2fr_1fr] gap-2 text-left text-xs text-muted-foreground lg:hidden'
export const usageRow =
  'relative grid items-center gap-x-2 gap-y-4 px-4 py-4 sm:gap-x-3 sm:px-5 grid-cols-[minmax(0,1fr)_auto_1rem] lg:grid-cols-[minmax(0,1fr)_5rem_8rem_8rem_7rem_7rem_1rem]'
