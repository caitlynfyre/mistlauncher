import { StrictMode } from "react"
import { createRoot } from "react-dom/client"
import "./index.css"
import App from "./App.tsx"
import { TooltipProvider } from "@/components/ui/tooltip"
import { ErrorBoundary } from "@/components/ErrorBoundary"

// No browser context menu or reload shortcuts: this is an app window, not a page.
window.addEventListener("contextmenu", (e) => {
  if (!(e.target as HTMLElement).closest("input, textarea, .selectable")) e.preventDefault()
})
window.addEventListener("keydown", (e) => {
  if (e.key === "F5" || (e.ctrlKey && e.key.toLowerCase() === "r")) e.preventDefault()
})

if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) {
  ;(await import("@/lib/devmock")).installDevMock()
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <TooltipProvider delay={300}>
      <ErrorBoundary>
        <App />
      </ErrorBoundary>
    </TooltipProvider>
  </StrictMode>,
)
