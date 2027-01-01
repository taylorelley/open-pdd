/** @jsxImportSource @opentui/solid */
// open-pdd control panel for OpenCode: a TUI plugin with a sidebar summary,
// a /pdd-panel menu (command palette too), dialogs to read every item and,
// on OpenCode 2.x, a session panel with the full status.
//
// One file serves both lines, as pdd-guard.ts does:
//   OpenCode 1.x (opencode-ai): loaded from .opencode/tui.json `plugin`;
//     default export { id, tui }.
//   OpenCode 2.x (@opencode/cli): discovered as .opencode/plugins/pdd-panel/tui.tsx;
//     default export { id, setup }.
//
// Everything it shows comes from agents/tools/pdd_panel.py. Approvals,
// sign-offs and change-request decisions go through `pdd_approve.py tui` in
// two steps, as /pdd-approve does: the preview is shown in full, then the
// person must TYPE the preview's confirmation code into a prompt before
// anything is recorded. Typing is required (not just Enter) because
// OpenCode's server can open TUI commands over HTTP, which a model with a
// shell could call; it cannot type into the dialog. docs/agents.md section 3.4.
//
// Generated into .opencode/plugins/pdd-panel/ by scripts/pdd_agents.py from
// agents/adapters/opencode/pdd-panel/. Edit the source, then re-run install.
import { createSignal } from "solid-js"
import { approveArgs, decisionsWaiting, failingGates, mark, previewCode, resultOf, summary } from "./logic.ts"

const ID = "open-pdd.panel"
const PANEL = "open-pdd.status"
const VIA = "panel:opencode"
const TOOLS = "agents/tools"

type Option<V> = { title: string; value: V; description?: string; category?: string; disabled?: boolean }
type Host = {
  toast: (message: string, variant?: "info" | "success" | "warning" | "error") => void
  select: <V>(title: string, options: Option<V>[]) => Promise<V | undefined>
  prompt: (title: string, description: string, placeholder?: string) => Promise<string | undefined>
  view: (title: string, text: string) => Promise<void>
  panel?: () => boolean
}

const [status, setStatus] = createSignal<any>(null)
const [busy, setBusy] = createSignal("")

// ------------------------------------------------------------------ the core (pdd_panel.py)

const TOOL_DIRS = [TOOLS, "pdd/agent/tools", "agents/tools"].filter((d) => !d.includes("{{"))
let located: { root: string; dir: string } | undefined

/**
 * Where the project root and the open-pdd tools are, looked for from the folder OpenCode
 * started in upwards, so a session started in a subfolder still runs every tool from the
 * project root (crate paths in the status are relative to it).
 */
async function locate(): Promise<{ root: string; dir: string }> {
  if (located) return located
  const start = process.cwd()
  let here = start
  for (let i = 0; i < 64; i++) {
    for (const dir of TOOL_DIRS) {
      if (await Bun.file(`${here}/${dir}/pdd_panel.py`).exists()) return (located = { root: here, dir })
    }
    const up = here.replace(/[\\/][^\\/]*$/, "")
    if (!up || up === here) break
    here = up
  }
  return { root: start, dir: TOOL_DIRS[0] ?? "pdd/agent/tools" }
}

/** A gate run's limit: pdd_panel.py stops the run and all it started at this point (PDD_PANEL_TIMEOUT). */
const RUN_LIMIT_S = Number(process.env.PDD_PANEL_TIMEOUT) || 3600

async function py(
  script: string, args: string[], env: Record<string, string> = {}, limitS = 600,
): Promise<{ ok: boolean; out: string }> {
  try {
    const { root, dir } = await locate()
    const proc = Bun.spawn(["python3", `${dir}/${script}`, ...args], {
      cwd: root, env: { ...process.env, ...env }, stdout: "pipe", stderr: "pipe", stdin: "ignore",
    })
    // A backstop so the panel is never busy for ever: the tools stop their own children first.
    // When it fires, its own outcome is the answer; the panel does not wait on the child's pipes.
    type Result = { ok: boolean; out: string }
    let timer: ReturnType<typeof setTimeout> | undefined
    let fired = false
    const backstop = new Promise<Result>(resolve => {
      timer = setTimeout(async () => {
        fired = true
        const late = `${script} did not finish within ${limitS} s`
        try {
          if (process.platform === "win32") {
            // Windows has no SIGTERM for pdd_panel.py to catch: stop the whole tree here, and wait for it.
            const code = await Bun.spawn(["taskkill", "/T", "/F", "/PID", String(proc.pid)],
              { stdout: "ignore", stderr: "ignore" }).exited
            resolve({ ok: false, out: code === 0 ? `${late} and was stopped.`
              : `${late}. Stopping it is NOT confirmed (taskkill exit ${code}): check for leftover processes.` })
          } else {
            proc.kill() // SIGTERM: pdd_panel.py stops the gate runner's process group, then exits
            const exited = await Promise.race([proc.exited.then(() => true), new Promise<boolean>(r => setTimeout(() => r(false), 10000))])
            resolve({ ok: false, out: exited ? `${late} and was stopped.`
              : `${late}. Stopping it is NOT confirmed (still running after 10 s): check for leftover processes.` })
          }
        } catch (e) {
          resolve({ ok: false, out: `${late}. Stopping it failed (${String(e)}): check for leftover processes.` })
        }
      }, (limitS + 30) * 1000)
    })
    const finished = (async (): Promise<Result> => {
      const [out, err] = await Promise.all([new Response(proc.stdout).text(), new Response(proc.stderr).text()])
      const code = await proc.exited
      return { ok: code === 0, out: out + (err ? `\n${err}` : "") }
    })()
    const result = await Promise.race([finished, backstop])
    clearTimeout(timer)
    // Once the backstop has fired, its outcome (after the stop finishes) is the answer.
    return fired ? await backstop : result
  } catch (e) {
    return { ok: false, out: `Could not run ${script}: ${String(e)}` }
  }
}

async function refresh(): Promise<any> {
  const r = await py("pdd_panel.py", ["status", "--json"])
  try {
    setStatus(JSON.parse(r.out))
  } catch {
    setStatus({ crates: [], error: r.out.slice(-2000) })
  }
  return status()
}

async function work(host: Host, label: string, fn: () => Promise<void>) {
  if (busy()) {
    host.toast(`open-pdd is still busy: ${busy()}`, "warning")
    return
  }
  setBusy(label)
  try {
    await fn()
  } finally {
    setBusy("")
    await refresh()
  }
}

// ------------------------------------------------------------------ text views

function overview(c: any): string {
  const lines = [
    `${c.name} (${c.path}), profile ${c.profile}${c.signed_approvals_required ? ", signed approvals required" : ""}`,
    `Stage: ${c.stage.label}`,
    `Next (${c.stage.who}): ${c.stage.next}`,
    "",
    "Reviews:",
    ...c.reviews.map((r: any) => `  ${mark(r.state)}${r.review} ${r.state}: ` +
      r.files.map((f: any) => `${f.file} ${f.state}${f.approver ? ` by ${f.approver} ${f.date}` : ""}${f.via && f.via !== "shell" ? ` via ${f.via}` : ""}${f.signed ? ", signed" : ""}${f.simulated ? ", SIMULATED" : ""}${f.autonomous ? ", AGENT (not a person's review)" : ""}`).join("; ")),
    `Lock (pdd.lock): ${c.lock.present ? "present" : "not written yet"}`,
    ...c.lock.files.filter((f: any) => f.state !== "match").map((f: any) => `  XX ${f.file} ${f.state}`),
    "",
    `Gates${c.gates ? ` (last run ${c.gates.ran_at})` : ": not run from the panel yet"}:`,
    ...(c.gates?.gates ?? []).map((g: any) => `  ${mark(g.status)}${g.gate.padEnd(13)} ${g.status}  ${g.summary || g.why || ""}`),
    "",
    `Trusted register: ${c.register.length} entries, ${c.register.filter((e: any) => e.pending).length} not signed off`,
    ...c.register.map((e: any) => `  ${e.pending ? ".. " : "ok "}${e.id} ${e.pending ? "sign-off pending" : e.signoff}`),
    "",
    `Change requests: ${c.change_requests.length}`,
    ...c.change_requests.map((r: any) => `  ${r.open ? ".. " : "ok "}${r.id} (${r.status})${r.proposal ? " with proposal" : ""}${r.stale.length ? ` STALE: ${r.stale.join(", ")}` : ""}: ${r.title}`),
    "",
    `Receipt: ${c.receipt.state}`,
    ...c.problems.map((p: string) => `PROBLEM: ${p}`),
  ]
  return lines.join("\n")
}

function sidebarLines(): string[] {
  const st = status()
  if (!st) return ["open-pdd: loading"]
  if (st.error) return ["open-pdd: status failed (/pdd-panel)"]
  if (!st.crates.length) return []
  const out = ["open-pdd"]
  for (const c of st.crates) {
    const failing = failingGates(c)
    const waiting = decisionsWaiting(c)
    out.push(`${c.stage.blocked ? "!" : waiting || failing.length ? "*" : " "} ${c.path.split("/").pop()}: ${c.stage.id}` +
      (failing.length ? ` ${failing.length} failing` : "") + (waiting ? ` ${waiting} to decide` : ""))
  }
  if (busy()) out.push(`working: ${busy()}`)
  out.push("/pdd-panel for more")
  return out
}

// ------------------------------------------------------------------ the menu

async function menu(host: Host) {
  const st = await refresh()
  if (st?.error) return host.view("open-pdd: pdd_panel.py failed", st.error)
  const crates = st?.crates ?? []
  if (!crates.length) return host.toast("No open-pdd crates here (no open-pdd.toml or intent.md found).", "info")
  const path = crates.length === 1 ? crates[0].path : await host.select("open-pdd: choose a crate",
    crates.map((c: any) => ({ title: c.name, value: c.path, description: summary(c) })))
  if (path) await crateMenu(host, path)
}

async function crateMenu(host: Host, path: string) {
  const c = status()?.crates.find((x: any) => x.path === path)
  if (!c) return
  const people = c.actions.filter((a: any) => a.human_only)
  const options: Option<string>[] = [
    { title: c.stage.label, value: "overview", description: `Next: ${c.stage.next}`, category: "Status" },
    ...(host.panel ? [{ title: "Open the status panel", value: "panel", category: "Status" }] : []),
    { title: "Run gates", value: "run:fast", category: "Run" },
    { title: "Run mutation (slow)", value: "run:mutate", category: "Run" },
    { title: "Generate receipt", value: "receipt:gen", category: "Run" },
    ...(c.gates?.gates ?? []).map((g: any) => ({ title: `${mark(g.status)}gate ${g.gate}: ${g.status}`, value: `show:gate:${g.gate}`, description: g.summary || g.why, category: "Gates" })),
    ...c.reviews.map((r: any) => ({ title: `${mark(r.state)}${r.review}: ${r.state}`, value: `show:${r.review}`, category: "Reviews (read the files)" })),
    ...c.requirements.map((q: any) => ({ title: `${q.id} [${q.evidence}]`, value: `show:${q.id}`, description: q.title, category: "Requirements" })),
    ...c.register.map((e: any) => ({ title: `${e.pending ? ".. " : "ok "}${e.id}`, value: `show:${e.id}`, description: e.what, category: "Trusted register" })),
    ...c.change_requests.map((r: any) => ({ title: `${r.open ? ".. " : "ok "}${r.id} (${r.status})`, value: `show:${r.id}`, description: r.title, category: "Change requests" })),
    { title: `Receipt: ${c.receipt.state}`, value: "show:receipt", category: "Receipt" },
    ...people.map((a: any) => ({ title: a.label, value: `act:${a.id}`, category: "For people only: approve, sign off, decide" })),
  ]
  const pick = await host.select(`open-pdd: ${c.name}`, options)
  if (!pick) return
  if (pick === "overview") return host.view(`open-pdd: ${c.name}`, overview(c))
  if (pick === "panel") {
    if (!host.panel?.()) await host.view(`open-pdd: ${c.name}`, overview(c))
    return
  }
  if (pick.startsWith("run:")) {
    const which = pick.slice(4)
    void work(host, `running ${which} gates on ${c.path}`, async () => {
      const r = await py("pdd_panel.py", ["run", c.path, which], { PDD_PANEL_TIMEOUT: String(RUN_LIMIT_S) }, RUN_LIMIT_S)
      let msg = r.out.split("\n")[0] ?? ""
      try {
        const res = JSON.parse(r.out)
        msg = res.error ? `Error: ${res.error}` : `gates ${res.status === "pass" ? "passed" : res.status === "incomplete" ? "incomplete: some did not run" : "FAILED"}`
      } catch { /* raw output */ }
      host.toast(`open-pdd ${c.path}: ${msg}`, msg.includes("passed") ? "success" : "warning")
    })
    return host.toast(`open-pdd: running ${which} gates on ${c.path}`, "info")
  }
  if (pick === "receipt:gen") {
    void work(host, "generating the receipt", async () => {
      const r = await py("pdd_panel.py", ["receipt", c.path])
      host.toast(`open-pdd: ${r.out.split("\n")[0]}`, r.ok ? "success" : "error")
    })
    return
  }
  if (pick.startsWith("show:")) {
    const item = pick.slice(5)
    const r = await py("pdd_panel.py", ["show", c.path, item])
    await host.view(`${c.path}: ${item}`, r.out)
    return crateMenu(host, path)
  }
  if (pick.startsWith("act:")) {
    const action = c.actions.find((a: any) => a.id === pick.slice(4))
    if (action) await approve(host, c, action)
  }
}

/** A person's approval, sign-off or decision: details, full preview, then the typed code. */
async function approve(host: Host, c: any, action: any) {
  const author = await host.prompt(`${action.label}: author`,
    "Name <email> of the person who directed the agent (the author). Under a standards profile the approver must be someone else.", "Name <email>")
  if (author === undefined) return
  const approver = await host.prompt(`${action.label}: approver`, "Blank: your git user.name and user.email.", "")
  if (approver === undefined) return
  const note = await host.prompt(`${action.label}: note`, "Optional.", "")
  if (note === undefined) return
  let sign = ""
  if (c.signed_approvals_required) {
    const key = await host.prompt(`${action.label}: SSH key`,
      `Signed approvals are required (${c.signed_approvals_required}). Path to your SSH signing key; blank uses PDD_SIGNING_KEY or git's.`, "")
    if (key === undefined) return
    sign = key
  }
  const flow = { tui: action.tui, author, approver, note, sign }
  const env = { PDD_APPROVE_VIA: VIA }
  const preview = await py("pdd_approve.py", ["tui", ...approveArgs(flow)], env)
  const code = previewCode(preview.out)
  await host.view(`Preview: ${action.label} (nothing recorded yet)`, preview.out)
  if (!code) return host.toast(`open-pdd: ${resultOf(preview.out)}`, "warning")
  const typed = await host.prompt(`Record: ${action.label}?`,
    `To record what the preview showed, type its code (${code}). Anything else records nothing.`, "code")
  if (typed === undefined || typed.trim() !== code) return host.toast("open-pdd: nothing recorded.", "info")
  const done = await py("pdd_approve.py", ["tui", ...approveArgs(flow, code)], env)
  await refresh()
  await host.view(`${action.label}: ${resultOf(done.out)}`, done.out)
}

/** A titled, scrollable text view for a dialog. */
function scrollView(title: string, text: string) {
  return (
    <box flexDirection="column" paddingLeft={2} paddingRight={2} paddingBottom={1}>
      <text>{title}</text>
      <scrollbox height={Math.max(8, (process.stdout.rows ?? 40) - 20)} focused>
        <text>{text}</text>
      </scrollbox>
      <text>up/down to scroll, esc to close</text>
    </box>
  )
}

// ------------------------------------------------------------------ OpenCode 1.x

function v1Host(api: any): Host {
  const D = api.ui
  return {
    toast: (message, variant = "info") => D.toast({ message, variant }),
    select: <V,>(title: string, options: Option<V>[]) => new Promise<V | undefined>(resolve => {
      D.dialog.replace(() => (
        <D.DialogSelect title={title} options={options}
          onSelect={(o: any) => { resolve(o.value); D.dialog.clear() }} />
      ), () => resolve(undefined))
    }),
    prompt: (title, description, placeholder) => new Promise<string | undefined>(resolve => {
      D.dialog.replace(() => (
        <D.DialogPrompt title={title} placeholder={placeholder} description={() => <text>{description}</text>}
          onConfirm={(v: string) => { resolve(v); D.dialog.clear() }}
          onCancel={() => { resolve(undefined); D.dialog.clear() }} />
      ), () => resolve(undefined))
    }),
    view: (title, text) => new Promise<void>(resolve => {
      // The dialog stack draws the frame; the content is ours.
      D.dialog.replace(() => scrollView(title, text), () => resolve())
      D.dialog.setSize("xlarge")
    }),
  }
}

async function tuiV1(api: any) {
  const host = v1Host(api)
  const open = () => { void menu(host) }
  // The legacy command API is what 1.19 runs plugins' slash commands through.
  if (api.command?.register) {
    api.command.register(() => [{ title: "open-pdd: control panel", value: "open-pdd.panel", category: "open-pdd",
      slash: { name: "pdd-panel" }, onSelect: open }])
  } else {
    api.keymap.registerLayer({
      commands: [{ name: "open-pdd.panel", title: "open-pdd: control panel", category: "open-pdd",
        namespace: "palette", slashName: "pdd-panel", run: open }],
    })
  }
  api.slots.register({
    order: 60,
    slots: { sidebar_content: () => <text>{sidebarLines().join("\n")}</text> },
  })
  api.event?.on?.("session.idle", () => { if (!busy()) void refresh() })
  const timer = setInterval(() => { if (!busy()) void refresh() }, 60000)
  api.lifecycle?.onDispose?.(() => clearInterval(timer))
  void refresh()
}

// ------------------------------------------------------------------ OpenCode 2.x

function v2Host(ctx: any): Host {
  const d = ctx.ui.dialog
  return {
    toast: (message, variant = "info") => ctx.ui.toast.show({ message, variant }),
    select: (title, options) => d.select({ title, options }),
    prompt: (title, description, placeholder) => d.prompt({ title, description, placeholder }),
    view: (title, text) => new Promise<void>(resolve => {
      d.show(() => scrollView(title, text), () => resolve())
      d.set({ size: "xlarge" })
    }),
    panel: () => ctx.ui.panel.open(PANEL),
  }
}

async function setupV2(ctx: any) {
  const host = v2Host(ctx)
  ctx.keymap.layer(() => ({
    mode: "global",
    commands: [{ id: "open-pdd.panel", title: "open-pdd: control panel", group: "open-pdd", palette: true, bind: false,
      slash: { name: "pdd-panel" }, run: () => { void menu(host) } }],
  }))
  ctx.ui.slot({ append: "sidebar.content", render: () => <text>{sidebarLines().join("\n")}</text> })
  ctx.ui.slot({
    append: "session.panel",
    render: (input: any) => input.name !== PANEL ? null : (
      <scrollbox focused={input.focused}>
        <text>{(status()?.crates ?? []).map((c: any) => overview(c)).join("\n\n----\n\n") || "open-pdd: no crates"}</text>
        <text>{busy() ? `\nworking: ${busy()}` : "\n/pdd-panel: run gates, read items, approve (people only)"}</text>
      </scrollbox>
    ),
  })
  ctx.data?.on?.("session.execution.succeeded", () => { if (!busy()) void refresh() })
  const timer = setInterval(() => { if (!busy()) void refresh() }, 60000)
  void refresh()
  return () => clearInterval(timer)
}

export default { id: ID, tui: tuiV1, setup: setupV2 }
