import { client } from './api'
import { canResume, returningFromSignIn } from './signInReturn'
import './styles.css'
import './theme'
import { workspaceQuery } from './workspace'

if (!returningFromSignIn && !canResume()) {
  void client.prefetchQuery(workspaceQuery)
}

const root = document.getElementById('root')
if (root) {
  void import('./App').then(({ start }) => start(root))
}
