import { Component, Suspense, type ReactNode } from 'react'
import { Notice } from '@/ui/Notice'
type Props = { children: ReactNode; fallback?: ReactNode; onError?: ReactNode; name: string }
export class Slot extends Component<Props, { failed: boolean }> {
  state = { failed: false }
  static getDerivedStateFromError() {
    return { failed: true }
  }
  render() {
    if (this.state.failed) {
      if (this.props.onError !== undefined) {
        return this.props.onError
      }
      return (
        <Notice
          error={new Error('Could not display ' + this.props.name + '.')}
          retry={() => this.setState({ failed: false })}
        />
      )
    }
    return <Suspense fallback={this.props.fallback ?? null}>{this.props.children}</Suspense>
  }
}
