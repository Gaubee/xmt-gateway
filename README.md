# xmt-gateway

小门童门禁/电梯二维码的私有化 Web 网关。Rust（axum）提供纯 JSON API，React + TypeScript 前端基于 [Kiln](https://github.com/HoneyPaptan/kiln) 设计系统构建。**前端已构建为静态资源，由后端单进程托管**，部署时只需跑一个二进制。

## 目录结构

```
.                    仓库根目录
├── src/             Rust 后端源码
├── Cargo.toml
├── config.example.toml  配置模板（复制为 config.toml 后填写）
├── Dockerfile       多阶段构建（Rust 编译 → debian-slim 运行）
├── docker-compose.yml   生产部署（从 GHCR 拉取镜像）
├── .github/workflows/docker.yml  GitHub Actions 构建并推送镜像到 GHCR
├── dist/            已构建的静态前端（index.html + assets）
├── xmt-web/         前端源码（React 19 + TS + Vite + Kiln 设计系统）
├── APK接口分析.md   APK 静态分析报告
└── README.md

> `config.toml` 含真实访问密码，已加入 `.gitignore`，不会提交到仓库。
```

## 快速开始

### 生产运行（前后端一起启动）

前端已构建好在 `dist/`，直接编译运行后端即可：

```bash
cargo build --release
CONFIG=config.toml ./target/release/xmt-gateway
```

浏览器打开 `http://服务器IP:3000`。Windows 下用 `target\release\xmt-gateway.exe`。

### Docker 部署（推荐）

镜像由 GitHub Actions 构建并推送到 GHCR，服务器零编译：

```bash
cp config.example.toml config.toml   # 填入强访问密码
mkdir -p data                         # 会话缓存目录（自动登录用）
docker compose up -d                  # 自动拉取镜像
```

> **自动登录**：登录会话写入持久化 Cookie（`session_hours`，默认 24h），登录信息同时落盘到 `data/info_cache.json`（权限 0600）。因此关闭浏览器重开、甚至服务重启/镜像升级后，只要在有效期内都会自动恢复登录和二维码，无需重新输入账号密码。`docker-compose.yml` 已把 `./data` 挂进容器，务必保留该卷，否则升级容器时缓存会丢失。

> **PWA / 打开速度**：前端是可安装的 PWA，二维码库在启动时异步预加载（不阻塞自动登录，进入二维码页即秒开）。Service Worker 采用版本化预缓存 + `skipWaiting`/`clientsClaim`：每次发布新版本会原子替换旧缓存、并自动把已打开的页面切到新版本（在后台或下次打开时），不会卡在旧缓存。前置 nginx 对带哈希的静态资源做长缓存、对 `sw.js`/`index.html`/`/api/` 禁用缓存。

镜像源：GHCR `ghcr.io/gaubee/xmt-gateway:latest`。若服务器直连 `ghcr.io` 拉层出现 `TLS handshake timeout`（国内网络常见），把 `docker-compose.yml` 里的镜像前缀换成南大 GHCR 加速源 `ghcr.nju.edu.cn/gaubee/xmt-gateway:latest`（该源同步公开镜像，速度与稳定性更好）。GHCR 包需设为 public 才能匿名拉取。

容器只监听 `127.0.0.1:3100`，由前置 nginx（本项目的 `edge` 容器，配置挂载在宿主机 `/etc/edge/conf.d/`）反向代理到域名 `xmt.gaubee.com`，复用 `*.gaubee.com` 通配符证书。如需本地构建镜像：`docker compose build`。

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

首次部署先复制模板：`cp config.example.toml config.toml`，然后编辑：

- `access_password`：旧版共享访问密码。**它不能当登录密码用**——曾导致登录成功但二维码为空；当前会明确拒绝并提示使用小门童账号密码。
- `manual_token_mode`：账号密码登录暂未调通时设为 `true`，网页密码框直接粘贴抓包 Token
- `visitor_max_hours` / `visitor_max_uses`：访客二维码上限（已固定 24 小时 / 6 次）
- 登录参数已实测确认：`p_password="passWd"`、`login_device="1"`、`p_token="userAccessToken"`，改配置即可生效，无需重新编译

## 功能

- 账号密码登录（参数可配置）
- 手动 Token 模式兜底
- 住户二维码（**完整复刻 APP 算法**：后端解密 `CardPwd` 并生成 `$OPEN,...*XX` 原文，前端只负责把原文画成二维码图片）
- 楼层权限展示（从用户信息自动提取）
- 访客二维码（强制上限 24 小时 / 6 次）
- HMAC 签名的会话 cookie，凭证不落盘、不写日志

### 住户二维码算法（已逐字节验证）

后端 `src/qr_payload.rs` 完整复现了 APP 的二维码原文生成逻辑（`cargo test` 有真实样本单元测试）：

1. `psw` = AES-256-CBC 解密 `CardPwd`（密钥 `SHA256("xiaomentong@AAbbCCddEEff1123")`，IV 全 0，PKCS7）
2. 正文 = 楼层位编码 + 房间号 + 电梯号 hex + 门牌 hex + 时间 + 结束时间 + userId + `N,N`
3. 签名 = `MD5((psw去空格大写 + "0000" + 正文).toUpperCase())` 前 16 位
4. 校验和 = `OPEN,` 之后所有字符逐字节 XOR

已用真实样本验证：`$OPEN,020004,1001,1,0,0,2612010154,1069786,N,N,859A09A590A66BAC*12`（MD5 与校验和均完全一致）。二维码原文带 30 分钟有效期，时间戳与签名随时间动态生成，属正常行为。上游 `ewm.php?p=<code>` 经 DEX 定位只用于**访客二维码** WebView，不是住户二维码来源。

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
