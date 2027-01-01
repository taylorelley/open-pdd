// The pdd-panel mod's state: what agents/tools/pdd_panel.py prints, and the
// approval flow a person is part way through. Shapes follow pdd_panel.py's
// `status --json`; fields the views do not read are left out.

export type PddFile = {
  file: string
  state: string
  exists?: boolean
  approver?: string
  date?: string
  via?: string
  simulated?: boolean
  autonomous?: boolean
  signed?: boolean
}

export type PddReview = { review: string; state: string; files: PddFile[] }

export type PddGate = {
  gate: string
  status: string
  why?: string
  summary?: string
  earlier?: string
  findings?: { severity?: string; location?: string; message?: string }[]
}

export type PddAction = {
  id: string
  kind: string
  label: string
  human_only?: boolean
  optional?: boolean
  slow?: boolean
  args?: string[]
  tui?: string[]
}

export type PddCrate = {
  path: string
  name: string
  profile: string
  signed_approvals_required?: string | null
  stage: { id: string; label: string; next: string; who: string; blocked: boolean }
  reviews: PddReview[]
  lock: { present: boolean; files: { file: string; state: string }[] }
  requirements: { id: string; title: string; evidence: string }[]
  register: { id: string; what: string; covers: string; signoff: string; pending: boolean }[]
  change_requests: {
    id: string
    title: string
    status: string
    open: boolean
    proposal: boolean
    files: string[]
    stale: string[]
  }[]
  receipt: { present: boolean; state: string; why?: string }
  gates: { ran_at?: string; status?: string; gates: PddGate[] } | null
  problems: string[]
  actions: PddAction[]
}

export type PddStatus = {
  root: string
  approve_command: string[]
  crates: PddCrate[]
  error?: string
}

/**
 * A person's approval, sign-off or decision in progress. `step` is
 * `details` (filling in author, note, key), `preview` (pdd_approve.py tui
 * printed what would be recorded and its code) or `done` (the result).
 */
export type PddFlow = {
  actionId: string
  label: string
  tui: string[]
  /** Which flow a preview or record belongs to (a cancelled flow's late result is dropped). */
  token: string
  step: 'details' | 'preview' | 'done'
  author: string
  approver: string
  note: string
  sign: string
  output: string
  code: string | null
}

export type PddView = { title: string; text: string }

declare module 'claude-code' {
  interface PluginState {
    'pdd-panel': {
      status: Shaped<PddStatus | null>
      crate: string
      tab: string
      busy: string
      view: Shaped<PddView | null>
      flow: Shaped<PddFlow | null>
    }
  }
}
