# xmt-gateway

小门童门禁/电梯二维码的私有化 Web 网关。Rust（axum）提供纯 JSON API，React + TypeScript 前端基于 [Kiln](https://github.com/HoneyPaptan/kiln) 设计系统构建。**前端已构建为静态资源，由后端单进程托管**，部署时只需跑一个二进制。

## 目录结构

```
.                    仓库根目录
├── src/             Rust 后端源码
├── Cargo.toml
├── config.toml      运行配置（参数名、service、访问密码等）
├── dist/            已构建的静态前端（index.html + assets）
├── xmt-web/         前端源码（React 19 + TS + Vite + Kiln 设计系统）
├── APK接口分析.md   APK 静态分析报告
└── README.md
```

## 快速开始

### 生产运行（前后端一起启动）

前端已构建好在 `dist/`，直接编译运行后端即可：

```bash
cargo build --release
CONFIG=config.toml ./target/release/xmt-gateway
```

浏览器打开 `http://服务器IP:3000`。Windows 下用 `target\release\xmt-gateway.exe`。

### 开发模式

```bash
# 终端 1：后端（在仓库根目录）
cargo run

# 终端 2：前端 Vite（/api 自动代理到 :3000）
cd xmt-web
bun install
bun run dev
```

打开 `http://127.0.0.1:5240`。

前端改动后重新生成静态产物：

```bash
cd xmt-web && bun run build   # 输出到 ../dist
```

## 配置

编辑 `config.toml`：

- `access_password`：旧版共享访问密码。**它不能当登录密码用**——曾导致登录成功但二维码为空；当前会明确拒绝并提示使用小门童账号密码。
- `manual_token_mode`：账号密码登录暂未调通时设为 `true`，网页密码框直接粘贴抓包 Token
- `visitor_max_hours` / `visitor_max_uses`：访客二维码上限（已固定 24 小时 / 6 次）
- 登录参数已实测确认：`p_password="passWd"`、`login_device="1"`、`p_token="userAccessToken"`，改配置即可生效，无需重新编译

## 功能

- 账号密码登录（参数可配置）
- 手动 Token 模式兜底
- 住户二维码（读取 `ewmCode`，由前端 `qrcode` 库在本地生成图片，不再嵌入上游页面）
- 楼层权限展示（从用户信息自动提取）
- 访客二维码（强制上限 24 小时 / 6 次）
- HMAC 签名的会话 cookie，凭证不落盘、不写日志

### 当前限制（重要）

`ewmCode.dy`（实测为单个数字，如 `1`）只是上游返回的**电梯码值**。APP 真正显示给读头的二维码，是本地按一套蓝牙协议字符串生成的（含时间戳、MD5、异或、校验和，见 `APK接口分析.md`），并非简单把这个码值编码。因此当前前端生成的图片**尚未验证可开梯**；如实测扫不开，需要继续把 APP 的协议算法完整移植到前端。上游 `ewm.php?p=<code>` 经 DEX 定位只用于**访客二维码**的 WebView，且无效参数会显示「暂无信息!」，不是住户二维码来源。

## API

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/api/health` | 健康检查 |
| GET | `/api/login` | 登录页配置 |
| POST | `/api/login` | 登录 `{account, password}` |
| POST | `/api/logout` | 退出 |
| GET | `/api/me` | 当前会话 |
| GET | `/api/qr` | 二维码数据 |
| POST | `/api/visitor` | 生成访客二维码 `{hours, uses, note}` |

## 登录接口（已实测打通，无需抓包）

登录是 **POST 表单**（不是 GET），关键参数：`userName`(手机号)、`passWd`(注意大写 W)、`login_device=1`、`imei`、`code`(传空，非真实验证码)、`lan`、`token`、`timestamp`。

- 之前 `code:7 验证码错误` 是误导文案：实际是用了 GET + 密码字段名错误 + 缺必填字段三者叠加；`code` 字段普通登录传空即可。
- `login_device=1` 时登录响应 `result.info` 直接返回完整用户信息：`token`、`userAccessToken`(JWT)、`xiaoqu_info`(含 `ewmCode` 电梯/门禁码、`lcqx/rlcqx` 楼层权限、`qrcodetime/qrcodenumber` 时效次数)。
- 会话同时用 `Set-Cookie: PHPSESSID` 维持。`GetBaseInfo` 在本网关返回 2001（另一套认证），因此 info 在登录时缓存到服务端内存，`/api/qr` 直接读缓存；返回前端的数据已脱敏。

完整逆向过程见 `APK接口分析.md` 第 2、3 节。

## 安全提醒

- 仅用于你自己有合法权限的门禁/电梯。
- 门禁属于物理安全系统，访客二维码不要公开发布或转发给不受信任的人。
- 公网部署务必设置强 `access_password`，强烈建议套 HTTPS（Nginx 反向代理）。
- 不要把任何真实账号凭证文件提交到 git（`.gitignore` 已排除 `.env` / `*.env`）。
