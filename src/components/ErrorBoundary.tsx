import { Component, type ReactNode } from "react"

/** Keeps a rendering bug from leaving a blank window: shows it, with a way back. */
export class ErrorBoundary extends Component<{ children: ReactNode }, { error: Error | null }> {
  state = { error: null as Error | null }

  static getDerivedStateFromError(error: Error) {
    return { error }
  }

  render() {
    if (!this.state.error) return this.props.children
    return (
      <div className="grid h-full place-items-center p-10">
        <div className="max-w-lg rounded-xl border border-destructive/30 bg-card p-6">
          <h1 className="text-lg font-semibold">Something in the launcher broke</h1>
          <p className="mt-1 text-sm text-muted-foreground">Your library is saved and a running game is not affected.</p>
          <pre className="selectable mt-4 max-h-48 overflow-auto rounded bg-black/40 p-3 text-xs whitespace-pre-wrap text-destructive">
            {this.state.error.message}
          </pre>
          <button
            onClick={() => this.setState({ error: null })}
            className="mt-4 rounded-md bg-secondary px-3 py-1.5 text-sm hover:bg-accent"
          >
            Try again
          </button>
        </div>
      </div>
    )
  }
}
