import type { ImessageLink } from './api'

export const LinkSteps = ({ link }: { link: ImessageLink }) => (
  <div className="grid gap-2 text-sm">
    <p>
      Send this message to <strong className="select-all">{link.number}</strong> from the number or email
      you entered. On an iPhone or Mac,{' '}
      <a
        className="font-medium underline"
        href={'sms:' + link.number + '?&body=' + encodeURIComponent(link.text)}
      >
        open it in Messages
      </a>
      .
    </p>
    <code className="rounded-lg border bg-muted p-3 text-xs break-all select-all">{link.text}</code>
    <p className="text-xs text-muted-foreground">
      The code works once, for 15 minutes. Don’t share it: whoever sends it can act as you.
    </p>
  </div>
)
