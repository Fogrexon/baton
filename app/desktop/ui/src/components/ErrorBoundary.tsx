import * as React from "react"
import { AlertTriangle } from "lucide-react"

import { Button } from "@/components/ui"

type State = { error: Error | null }

/**
 * 描画中の例外でアプリ全体が消えないようにする（第二層）。
 * 何が起きたかを短く出し、再読み込みできるようにする。
 */
export class ErrorBoundary extends React.Component<{ children: React.ReactNode }, State> {
  state: State = { error: null }

  static getDerivedStateFromError(error: Error): State {
    return { error }
  }

  componentDidCatch(error: Error, info: React.ErrorInfo) {
    const record = `${error.name}: ${error.message}\n${error.stack ?? ""}\n${info.componentStack ?? ""}`
    ;(window as { __winDevErrors?: string[] }).__winDevErrors?.push(`react: ${record}`)
    console.error("win-dev: render error", error, info)
  }

  render() {
    const error = this.state.error
    if (error === null) return this.props.children
    return (
      <div className="win-dev-panel items-center justify-center p-8 text-center">
        <AlertTriangle className="mb-3 h-8 w-8 text-amber-400" />
        <h1 className="text-[16px] font-semibold">問題が起きました</h1>
        <p className="mt-1 max-w-[520px] text-[13px] text-muted-foreground">
          画面の描画中にエラーが発生しました。再読み込みで直ることがあります。
        </p>
        <pre className="mt-3 max-h-[120px] w-full overflow-auto rounded-lg border border-border/60 bg-muted/40 p-2.5 text-left font-mono text-[11.5px] text-muted-foreground">
          {error.message}
        </pre>
        <div className="mt-4 flex gap-2">
          <Button onClick={() => this.setState({ error: null })}>再読み込み</Button>
          <Button
            variant="outline"
            onClick={() => {
              this.setState({ error: null })
              window.location.reload()
            }}
          >
            アプリを再起動
          </Button>
        </div>
      </div>
    )
  }
}
