type Envelope<T> = { ok: boolean; msg?: string; data?: T }

async function req<T>(path: string, init?: RequestInit): Promise<T> {
  let res: Response
  try {
    res = await fetch(`/api${path}`, {
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      ...init,
    })
  } catch {
    throw new Error("无法连接后端服务")
  }

  let body: Envelope<T>
  try {
    body = await res.json()
  } catch {
    throw new Error(`HTTP ${res.status} 返回不是 JSON`)
  }

  if (res.status === 401 && path !== "/login") {
    window.dispatchEvent(new CustomEvent("xmt-unauthorized"))
  }
  if (!res.ok || body.ok === false) {
    throw new Error(body.msg || `请求失败 (${res.status})`)
  }
  return body.data as T
}

export type LoginInfo = {
  manual_token_mode: boolean
  need_access_password: boolean
  visitor_max_hours: number
  visitor_max_uses: number
}

export type Me = { account: string; expires_at: string; is_admin: boolean }

export type QrData = {
  ewm_code: string | null
  /** Raw payload encoded into the QR image on the client side. */
  qr_content: string | null
  /** When the payload was generated (Unix seconds) and its validity window. */
  generated_at: number
  valid_seconds: number
  qr_url: string | null
  floors: string[]
  display_name: string
  communities: Array<{
    name: string | null
    menpai: string | null
    fangjian: string | null
    lcqx: string | null
    rlcqx: string | null
    qrcodetime: string | null
    qrcodenumber: string | null
  }>
}

export type VisitorResult = {
  ok: boolean
  msg: string
  hours: number
  uses: number
  /** Raw payload to encode into the visitor QR image. */
  qr_content: string | null
  valid_until: string | null
  upstream: unknown
}

export const api = {
  loginInfo: () => req<LoginInfo>("/login", { method: "GET" }),
  login: (account: string, password: string) =>
    req<{ admin: boolean; account: string }>("/login", {
      method: "POST",
      body: JSON.stringify({ account, password }),
    }),
  logout: () => req<null>("/logout", { method: "POST" }),
  me: () => req<Me>("/me"),
  qr: () => req<QrData>("/qr"),
  visitor: (hours: number, uses: number, note: string) =>
    req<VisitorResult>("/visitor", {
      method: "POST",
      body: JSON.stringify({ hours, uses, note }),
    }),
}
