import { useEffect, useState } from "react"
import { ArrowLeftIcon, LogOutIcon, QrCodeIcon, TicketIcon } from "lucide-react"
import QRCode from "qrcode"
import { Badge, Button, Divider, Panel, PanelBody, PanelFoot, Spinner, Stage, Text } from "../system"
import { api, type LoginInfo, type Me, type QrData, type VisitorResult } from "./api"
import { Notice, PasswordField, TextField } from "./ui"
import "./app.css"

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
        <Panel className="s-panel">
          <PanelBody>
            <div className="s-center"><Spinner /></div>
          </PanelBody>
        </Panel>
      ) : null}

      {view === "login" ? (
        <LoginView
          limits={limits}
          onLogin={onLogin}
        />
      ) : null}

      {view === "qr" && me ? (
        <QrView
          me={me}
          onVisitor={() => setView("visitor")}
          onLogout={onLogout}
        />
      ) : null}

      {view === "visitor" && limits ? (
        <VisitorView
          limits={limits}
          onBack={() => setView("qr")}
          onLogout={onLogout}
        />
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
    <div className="s-topbar">
      <div className="s-topbar-title">
        {onBack ? (
          <Button variant="quiet" aria-label="返回" onClick={onBack} className="s-iconbtn">
            <ArrowLeftIcon aria-hidden="true" />
          </Button>
        ) : null}
        <Text kind="heading">{title}</Text>
      </div>
      {onLogout ? (
        <Button variant="quiet" onClick={onLogout} data-sound="off">
          <LogOutIcon aria-hidden="true" />
          退出
        </Button>
      ) : null}
    </div>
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
    <>
      <TopBar title="门禁二维码" />
      <Panel className="s-panel">
        <PanelBody>
          <Text kind="title" tone="soft" className="s-lead">
            登录以生成你的电梯与门禁二维码。凭证只保存在你自己的服务器上。
          </Text>
          {limits?.manual_token_mode ? (
            <Notice tone="ok">手动 Token 模式：在密码框填入从 APP 抓包得到的 Token。</Notice>
          ) : null}
          {error ? <Notice tone="err">{error}</Notice> : null}
          <form onSubmit={submit}>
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
            <Button type="submit" variant="accent" block disabled={busy} className="s-submit">
              {busy ? <Spinner /> : "登录"}
            </Button>
          </form>
        </PanelBody>
        <PanelFoot>
          <Text kind="micro" tone="dim">私有部署 · 会话 24 小时有效</Text>
        </PanelFoot>
      </Panel>
    </>
  )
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

  useEffect(() => {
    let alive = true
    void api.qr().then((d) => { if (alive) setQr(d) }).catch((e) => {
      if (alive) setError(e instanceof Error ? e.message : "加载失败")
    })
    return () => { alive = false }
  }, [])

  useEffect(() => {
    let alive = true
    const content = qr?.qr_content
    if (!content) { setQrImage(null); return }
    void QRCode.toDataURL(content, {
      width: 640,
      margin: 2,
      errorCorrectionLevel: "H",
    }).then((url) => { if (alive) setQrImage(url) }).catch((e) => {
      if (alive) setError(e instanceof Error ? e.message : "二维码生成失败")
    })
    return () => { alive = false }
  }, [qr])

  return (
    <>
      <TopBar title="我的二维码" onLogout={onLogout} />
      <Panel className="s-panel">
        <PanelBody>
          <div className="s-meta">
            <Badge>{me.account}</Badge>
            <Text kind="caption" tone="dim">有效至 {me.expires_at}</Text>
          </div>
          <Divider />
          <Text kind="label" tone="soft">楼层权限</Text>
          <div className="s-tags">
            {qr && qr.floors.length > 0 ? (
              qr.floors.map((f) => <Badge key={f} tone="quiet">{f}</Badge>)
            ) : (
              <Text kind="caption" tone="dim">未从用户信息解析到楼层</Text>
            )}
          </div>
        </PanelBody>
      </Panel>

      <Panel className="s-panel">
        <PanelBody>
          {error ? <Notice tone="err">{error}</Notice> : null}
          {!qr && !error ? (
            <div className="s-center"><Spinner /></div>
          ) : null}
          {qr && qr.qr_content && qrImage ? (
            <div className="s-qr">
              <img src={qrImage} alt="门禁二维码" className="s-qrimg" />
              <a href={qrImage} download="menjin-qrcode.png" className="s-link">
                保存二维码图片
              </a>
              <Text kind="micro" tone="dim" className="s-qrpayload">
                二维码原文：{qr.qr_content}
              </Text>
            </div>
          ) : null}
          {qr && !qr.qr_content ? (
            <Notice tone="err">未获取到二维码内容，请使用小门童 APP 的账号密码登录（不是访问密码）。</Notice>
          ) : null}
        </PanelBody>
      </Panel>

      <Button variant="key" block onClick={onVisitor}>
        <TicketIcon aria-hidden="true" />
        访客二维码
      </Button>
    </>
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
  const [error, setError] = useState("")
  const [busy, setBusy] = useState(false)

  const submit = async (e: React.FormEvent) => {
    e.preventDefault()
    setBusy(true)
    setError("")
    try {
      setResult(await api.visitor(hours, uses, note))
    } catch (e) {
      setError(e instanceof Error ? e.message : "提交失败")
    } finally {
      setBusy(false)
    }
  }

  return (
    <>
      <TopBar title="访客二维码" onBack={onBack} onLogout={onLogout} />
      <Panel className="s-panel">
        <PanelBody>
          <Notice tone="err">
            访客二维码是通行凭证，请勿公开发布。最长 {limits.visitor_max_hours} 小时，最多 {limits.visitor_max_uses} 次。
          </Notice>
          <form onSubmit={submit}>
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
            <TextField
              label="备注（仅本地显示）"
              value={note}
              onValueChange={setNote}
              placeholder="例如：朋友来访"
            />
            <Button type="submit" variant="accent" block disabled={busy}>
              {busy ? <Spinner /> : "生成访客二维码"}
            </Button>
          </form>
          {error ? <Notice tone="err">{error}</Notice> : null}
          {result ? (
            <div className="s-result">
              <Divider />
              <Text kind="title">{result.msg}</Text>
              <Text kind="caption" tone="dim">
                {result.hours} 小时 / {result.uses} 次
              </Text>
              <pre className="s-pre">{JSON.stringify(result.upstream, null, 2)}</pre>
            </div>
          ) : null}
        </PanelBody>
      </Panel>
      <Button variant="quiet" block onClick={onBack}>
        <QrCodeIcon aria-hidden="true" />
        返回我的二维码
      </Button>
    </>
  )
}
