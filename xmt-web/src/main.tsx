import { StrictMode } from "react"
import { createRoot } from "react-dom/client"
import "./styles/base.css"
import "./system/system.css"
import { bindSound } from "./system"
import { App } from "./app/App"
import { setupPWA } from "./app/pwa"

bindSound()
setupPWA()

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
)
