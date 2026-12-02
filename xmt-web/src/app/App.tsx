import { useCallback, useEffect, useState } from "react"
import {
  ArrowLeftIcon,
  CheckIcon,
  ChevronDownIcon,
  ClockIcon,
  CopyIcon,
  DownloadIcon,
  HomeIcon,
  KeyRoundIcon,
  LogOutIcon,
  QrCodeIcon,
  ShieldCheckIcon,
  TicketIcon,
} from "lucide-react"
import { Divider, Spinner, Stage, Text } from "../system"
import { api, type LoginInfo, type Me, type QrData, type VisitorResult } from "./api"
import { preloadQR, renderQR } from "./qr"
import { Notice, PasswordField, TextField } from "./ui"
import "./app.css"

// Kick off the QR library download at module load, in parallel with the
// auto-login request below. It never blocks login or first paint.
preloadQR()

type View = "loading" | "login" | "qr" | "visitor"

export function App() {
  const [view, setView] = useState<View>("loading")
  const [me, setMe] = useState<Me | null>(null)
  const [limits, setLimits] = useState<LoginInfo | null>(null)

  useEffect(() => {
    const onUnauthorized = () => {
      setMe(null)
      setView("login")
    }
    window.addEventListener("xmt-unauthorized", onUnauthorized)
    return () => window.removeEventListener("xmt-unauthorized", onUnauthorized)
  }, [])

  useEffect(() => {
    void (async () => {
      try {
        const [who, info] = await Promise.all([api.me(), api.loginInfo()])
        setMe(who)
        setLimits(info)
        setView("qr")
      } catch {
        try {
          setLimits(await api.loginInfo())
        } catch {
          /* backend may still be starting */
        }
        setView("login")
      }
    })()
  }, [])

  const onLogin = async (account: string, password: string, setError: (s: string) => void) => {
    try {
      await api.login(account, password)
      const who = await api.me()
      setMe(who)
      setView("qr")
    } catch (e) {
      setError(e instanceof Error ? e.message : "登录失败")
    }
  }

  const onLogout = async () => {
    try {
      await api.logout()
    } catch {
      /* ignore */
    }
    setMe(null)
    setView("login")
  }

  return (
    <Stage glyph="none" className="s-stage">
      {view === "loading" ? (
        <div className="s-page s-page--center">
          <div className="s-center"><Spinner /></div>
        </div>
      ) : null}

      {view === "login" ? (
        <LoginView limits={limits} onLogin={onLogin} />
      ) : null}

      {view === "qr" && me ? (
        <QrView me={me} onVisitor={() => setView("visitor")} onLogout={onLogout} />
      ) : null}

      {view === "visitor" && limits ? (
        <VisitorView limits={limits} onBack={() => setView("qr")} onLogout={onLogout} />
      ) : null}
    </Stage>
  )
}

function TopBar({
  title,
  onBack,
  onLogout,
}: {
  title: string
  onBack?: () => void
  onLogout?: () => void
}) {
  return (
    <header className="s-topbar">
      <div className="s-topbar-title">
        {onBack ? (
          <button type="button" aria-label="返回" onClick={onBack} className="s-iconbtn">
            <ArrowLeftIcon aria-hidden="true" />
          </button>
        ) : null}
        <span className="s-topbar-name">{title}</span>
      </div>
      {onLogout ? (
        <button type="button" className="s-topbar-action" onClick={onLogout}>
          <LogOutIcon aria-hidden="true" />
          <span>退出</span>
        </button>
      ) : null}
    </header>
  )
}

function LoginView({
  limits,
  onLogin,
}: {
  limits: LoginInfo | null
  onLogin: (account: string, password: string, setError: (s: string) => void) => void
}) {
  const [account, setAccount] = useState("")
  const [password, setPassword] = useState("")
  const [error, setError] = useState("")
  const [busy, setBusy] = useState(false)

  const submit = (e: React.FormEvent) => {
    e.preventDefault()
    if (!account.trim() || !password.trim()) {
      setError("请填写账号和密码")
      return
    }
    setBusy(true)
    setError("")
    void onLogin(account.trim(), password.trim(), (msg) => {
      setError(msg)
      setBusy(false)
    })
  }

  return (
    <div className="s-page">
      <div className="s-brand">
        <div className="s-brand-mark"><QrCodeIcon aria-hidden="true" /></div>
        <div className="s-brand-copy">
          <h1 className="s-brand-title">门禁二维码</h1>
          <p className="s-brand-subtitle">小门童 · 私有部署</p>
        </div>
      </div>

      <section className="s-card">
        <p className="s-card-lead">登录以生成你的电梯与门禁二维码。凭证只保存在你自己的服务器上。</p>
        {limits?.manual_token_mode ? (
          <Notice tone="ok">手动 Token 模式：在密码框填入从 APP 抓包得到的 Token。</Notice>
        ) : null}
        {error ? <Notice tone="err">{error}</Notice> : null}
        <form onSubmit={submit} className="s-form">
          <TextField
            label="账号（手机号）"
            value={account}
            onValueChange={setAccount}
            placeholder="输入手机号"
            autoComplete="username"
          />
          <PasswordField
            label={limits?.manual_token_mode ? "Token" : "密码"}
            value={password}
            onValueChange={setPassword}
            placeholder="输入密码或 Token"
          />
          <button type="submit" className="s-button s-button--accent s-button--block s-submit" disabled={busy}>
            {busy ? <Spinner /> : "登录"}
          </button>
        </form>
      </section>

      <p className="s-footnote"><ShieldCheckIcon aria-hidden="true" /> 私有部署 · 会话 24 小时有效</p>
    </div>
  )
}

/** Turn raw backend floor strings like `fangjian:1001` into friendly labels. */
const FLOOR_LABELS: Record<string, string> = {
  fangjian: "房间",
  menpai: "门牌",
  lcqx: "楼层权限",
  rlcqx: "远程楼层",
  room_number_lcqx: "房号权限",
}
function friendlyFloor(item: string): { label: string; value: string } {
  const i = item.indexOf(":")
  if (i < 0) return { label: "权限", value: item }
  const key = item.slice(0, i)
  return { label: FLOOR_LABELS[key] ?? key, value: item.slice(i + 1) }
}
function prettyExpiry(s: string): string {
  return s.replace(/^\d{4}-/, "")
}

function QrView({
  me,
  onVisitor,
  onLogout,
}: {
  me: Me
  onVisitor: () => void
  onLogout: () => void
}) {
  const [qr, setQr] = useState<QrData | null>(null)
  const [qrImage, setQrImage] = useState<string | null>(null)
  const [error, setError] = useState("")
  const [copied, setCopied] = useState(false)
  const [showPayload, setShowPayload] = useState(false)
  const [refreshing, setRefreshing] = useState(false)
  const [nowSec, setNowSec] = useState(() => Math.floor(Date.now() / 1000))

  // The APP regenerates the payload on every popup open (30-min validity).
  // We re-request periodically so the code never expires while the page is open.
  const refresh = useCallback(async () => {
    setRefreshing(true)
    try {
      const d = await api.qr()
      setQr(d)
      setError("")
    } catch (e) {
      setError(e instanceof Error ? e.message : "加载失败")
    } finally {
      setRefreshing(false)
      setNowSec(Math.floor(Date.now() / 1000))
    }
  }, [])

  useEffect(() => {
    void refresh()
    // Re-fetch well before the 30-minute validity expires.
    const timer = window.setInterval(() => { void refresh() }, 60_000)
    // Refresh immediately when the tab becomes visible again (user came back).
    const onVisible = () => { if (document.visibilityState === "visible") void refresh() }
    document.addEventListener("visibilitychange", onVisible)
    // 1-second tick for the countdown display.
    const ticker = window.setInterval(() => setNowSec(Math.floor(Date.now() / 1000)), 1000)
    return () => {
      window.clearInterval(timer)
      window.clearInterval(ticker)
      document.removeEventListener("visibilitychange", onVisible)
    }
  }, [refresh])

  // Seconds left before the current payload expires.
  const remaining = qr
    ? Math.max(0, qr.generated_at + qr.valid_seconds - nowSec)
    : 0
  const expired = !!qr?.qr_content && remaining <= 0

  useEffect(() => {
    let alive = true
    const content = qr?.qr_content
    if (!content) { setQrImage(null); return }
    void renderQR(content, {
      width: 720,
      margin: 2,
      errorCorrectionLevel: "H",
    }).then((url) => { if (alive) setQrImage(url) }).catch((e) => {
      if (alive) setError(e instanceof Error ? e.message : "二维码生成失败")
    })
    return () => { alive = false }
  }, [qr])

  const copyPayload = async () => {
    if (!qr?.qr_content) return
    try {
      await navigator.clipboard.writeText(qr.qr_content)
      setCopied(true)
      window.setTimeout(() => setCopied(false), 1600)
    } catch {
      setShowPayload(true)
    }
  }

  const floors = (qr?.floors ?? []).map(friendlyFloor)

  return (
    <div className="s-page">
      <TopBar title="我的二维码" onLogout={onLogout} />

      <section className="s-card s-account">
        <div className="s-account-row">
          <span className="s-account-avatar"><HomeIcon aria-hidden="true" /></span>
          <div className="s-account-main">
            <span className="s-account-id">{me.account}</span>
            <span className="s-account-expiry"><ClockIcon aria-hidden="true" /> 有效至 {prettyExpiry(me.expires_at)}</span>
          </div>
        </div>
        <Divider />
        <div className="s-section-head">
          <KeyRoundIcon aria-hidden="true" />
          <span>楼层权限</span>
        </div>
        {floors.length > 0 ? (
          <div className="s-floors">
            {floors.map((f, idx) => (
              <div className="s-floor" key={`${f.label}-${idx}`}>
                <span className="s-floor-label">{f.label}</span>
                <span className="s-floor-value">{f.value}</span>
              </div>
            ))}
          </div>
        ) : (
          <Text kind="caption" tone="dim">未从用户信息解析到楼层</Text>
        )}
      </section>

      <section className="s-card s-qr-card">
        {error ? <Notice tone="err">{error}</Notice> : null}
        {!qr && !error ? (
          <div className="s-center"><Spinner /></div>
        ) : null}
        {qr && !qr.qr_content ? (
          <Notice tone="err">未获取到二维码内容，请使用小门童 APP 的账号密码登录（不是访问密码）。</Notice>
        ) : null}
        {qr && qr.qr_content && qrImage ? (
          <div className="s-qr">
            <div className="s-qr-frame">
              <img src={qrImage} alt="门禁二维码" className="s-qrimg" />
            </div>
            <p className="s-qr-hint">将二维码对准电梯读头扫码区</p>
            <p className={`s-qr-validity${expired ? " is-expired" : ""}`}>
              <ClockIcon aria-hidden="true" />
              {expired
                ? "二维码已过期，正在刷新…"
                : `有效剩余 ${Math.floor(remaining / 60)}:${String(remaining % 60).padStart(2, "0")} · 自动刷新`}
            </p>
            <div className="s-qr-actions">
              <button type="button" className="s-button s-button--quiet" onClick={() => void refresh()} disabled={refreshing}>
                <QrCodeIcon aria-hidden="true" /> {refreshing ? "刷新中…" : "立即刷新"}
              </button>
              <a className="s-button s-button--accent" href={qrImage} download="menjin-qrcode.png">
                <DownloadIcon aria-hidden="true" /> 保存图片
              </a>
              <button type="button" className="s-button s-button--quiet" onClick={copyPayload}>
                {copied ? <CheckIcon aria-hidden="true" /> : <CopyIcon aria-hidden="true" />}
                {copied ? "已复制" : "复制原文"}
              </button>
            </div>
            <div className="s-payload">
              <button type="button" className="s-payload-toggle" onClick={() => setShowPayload((v) => !v)} aria-expanded={showPayload}>
                <span>二维码原文</span>
                <ChevronDownIcon aria-hidden="true" data-open={showPayload} />
              </button>
              {showPayload ? <code className="s-payload-text">{qr.qr_content}</code> : null}
            </div>
          </div>
        ) : null}
      </section>

      <button type="button" className="s-button s-button--key s-button--block s-visitor-cta" onClick={onVisitor}>
        <TicketIcon aria-hidden="true" />
        访客二维码
      </button>
    </div>
  )
}

function VisitorView({
  limits,
  onBack,
  onLogout,
}: {
  limits: LoginInfo
  onBack: () => void
  onLogout: () => void
}) {
  const [hours, setHours] = useState(4)
  const [uses, setUses] = useState(2)
  const [note, setNote] = useState("")
  const [result, setResult] = useState<VisitorResult | null>(null)
  const [qrImage, setQrImage] = useState<string | null>(null)
  const [error, setError] = useState("")
  const [busy, setBusy] = useState(false)

  const submit = async (e: React.FormEvent) => {
    e.preventDefault()
    setBusy(true)
    setError("")
    setResult(null)
    setQrImage(null)
    try {
      setResult(await api.visitor(hours, uses, note))
    } catch (e) {
      setError(e instanceof Error ? e.message : "提交失败")
    } finally {
      setBusy(false)
    }
  }

  useEffect(() => {
    let alive = true
    const content = result?.qr_content
    if (!content) { setQrImage(null); return }
    void renderQR(content, {
      width: 720,
      margin: 2,
      errorCorrectionLevel: "H",
    }).then((url) => { if (alive) setQrImage(url) }).catch(() => {
      if (alive) setQrImage(null)
    })
    return () => { alive = false }
  }, [result])

  return (
    <div className="s-page">
      <TopBar title="访客二维码" onBack={onBack} onLogout={onLogout} />
      <section className="s-card">
        <Notice tone="err">
          访客二维码是通行凭证，请勿公开发布。最长 {limits.visitor_max_hours} 小时，最多 {limits.visitor_max_uses} 次。
        </Notice>
        <form onSubmit={submit} className="s-form">
          <div className="s-form-grid">
            <TextField
              label={`有效小时数（上限 ${limits.visitor_max_hours}）`}
              value={String(hours)}
              onValueChange={(v) => setHours(Number(v) || 0)}
              type="number"
            />
            <TextField
              label={`有效次数（上限 ${limits.visitor_max_uses}）`}
              value={String(uses)}
              onValueChange={(v) => setUses(Number(v) || 0)}
              type="number"
            />
          </div>
          <TextField
            label="备注（仅本地显示）"
            value={note}
            onValueChange={setNote}
            placeholder="例如：朋友来访"
          />
          <button type="submit" className="s-button s-button--accent s-button--block" disabled={busy}>
            {busy ? <Spinner /> : "生成访客二维码"}
          </button>
        </form>
        {error ? <Notice tone="err">{error}</Notice> : null}
        {result && !result.ok ? (
          <Notice tone="err">{result.msg || "生成失败，请检查上游服务"}</Notice>
        ) : null}
        {result && result.ok && result.qr_content && qrImage ? (
          <div className="s-result">
            <Divider />
            <Text kind="title">访客二维码已生成</Text>
            <div className="s-qr">
              <div className="s-qr-frame">
                <img src={qrImage} alt="访客二维码" className="s-qrimg" />
              </div>
              <p className="s-qr-hint">将二维码对准电梯读头扫码区</p>
              <p className="s-qr-validity"><ClockIcon aria-hidden="true" />
                {result.hours} 小时内有效 · 最多 {result.uses} 次
                {result.valid_until ? ` · 有效至 ${prettyExpiry(result.valid_until)}` : ""}
              </p>
              <div className="s-qr-actions">
                <a className="s-button s-button--accent" href={qrImage} download="visitor-qrcode.png">
                  <DownloadIcon aria-hidden="true" /> 保存图片
                </a>
              </div>
            </div>
          </div>
        ) : null}
      </section>
      <button type="button" className="s-button s-button--quiet s-button--block" onClick={onBack}>
        <QrCodeIcon aria-hidden="true" />
        返回我的二维码
      </button>
    </div>
  )
}
