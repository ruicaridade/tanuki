import { client } from './api'
import { returningFromSignIn } from './signInReturn'
import './styles.css'
import './theme'
import { workspaceQuery } from './workspace'

if (!returningFromSignIn) {
  void client.prefetchQuery(workspaceQuery)
}

const root = document.getElementById('root')
if (root) {
  void import('./App').then(({ start }) => start(root))
}
