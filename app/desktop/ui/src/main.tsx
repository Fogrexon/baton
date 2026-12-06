import React from "react"
import ReactDOM from "react-dom/client"
import App from "./App"
import { ErrorBoundary } from "./components/ErrorBoundary"
import { setupI18n } from "./i18n"
import "./index.css"

setupI18n()

// 試験・切り分け用: 画面が消える前に例外を控えておく（WebDriver から読める）。
const store: string[] = []
;(window as { __winDevErrors?: string[] }).__winDevErrors = store
window.addEventListener("error", (event) => {
  store.push(`error: ${event.message} @ ${event.filename}:${event.lineno}:${event.colno}`)
})
window.addEventListener("unhandledrejection", (event) => {
  store.push(`rejection: ${String((event as PromiseRejectionEvent).reason)}`)
})

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <ErrorBoundary>
      <App />
    </ErrorBoundary>
  </React.StrictMode>,
)
