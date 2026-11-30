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

- `access_password`：网页访问密码，**公网部署务必改成强密码**
- `manual_token_mode`：账号密码登录暂未调通时设为 `true`，网页密码框直接粘贴抓包 Token
- `visitor_max_hours` / `visitor_max_uses`：访客二维码上限（已固定 24 小时 / 6 次）
- `p_password` / `p_token` 等参数名：待抓包确认后填入，改配置即可生效，无需重新编译

## 功能

- 账号密码登录（参数可配置）
- 手动 Token 模式兜底
- 住户二维码（读取 `ewmCode`，嵌入上游二维码页面）
- 楼层权限展示（从用户信息自动提取）
- 访客二维码（强制上限 24 小时 / 6 次）
- HMAC 签名的会话 cookie，凭证不落盘、不写日志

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

## 待办：抓包补全参数

账号密码登录的密码字段名尚未从静态分析确定。用 HttpCanary / Charles / mitmproxy 抓一次 APP 真实登录请求，把完整 query 和响应 JSON 填进 `config.toml` 的 `p_password` / `p_token` 等字段即可，无需改代码。详见 `APK接口分析.md`。

## 安全提醒

- 仅用于你自己有合法权限的门禁/电梯。
- 门禁属于物理安全系统，访客二维码不要公开发布或转发给不受信任的人。
- 公网部署务必设置强 `access_password`，强烈建议套 HTTPS（Nginx 反向代理）。
- 不要把任何真实账号凭证文件提交到 git（`.gitignore` 已排除 `.env` / `*.env`）。
