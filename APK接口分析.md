# 小门童 APP 接口分析

分析对象：`com.xiaomentong.elevator` v4.5.3（北京小门童科技有限公司）
APK 来源：360 应用商店，包名 `com.xiaomentong.elevator_453.apk`（约 80 MB）
分析方式：DEX 静态分析 + 目标网关实测

---

## 1. 已确认的核心信息

### 1.1 服务器与网关

| 项 | 值 | 说明 |
|---|---|---|
| API 主机 | `https://xmtapi.xiaomentong.cc` | 主业务域名 |
| 业务网关 | `/xiaomentong/server/Main/tikong/` | 梯控业务网关，实测可用 |
| 二维码页 | `/xiaomentong/ewm.php?p=<code>` | APP 内打开的二维码页面 |
| 响应格式 | `{"ret":200,"result":{...},"debug":{...}}` | ThinkPHP 风格，debug.version=1.4.2 |
| 错误格式 | `{"code":2001,"msg":"账户登录异常，请重新登陆"}` | 认证层拦截时的另一套格式 |

### 1.2 服务分派机制

网关通过 `service` 参数分派业务，形如 `?service=User.Login`。
`userName` 是网关的必需参数，缺失时返回：`非法请求：缺少必要参数userName`。

### 1.3 从 APK 提取的完整 service 列表

**用户与认证**
```
User.Login                  登录
User.CheckVerificationCode  校验验证码
User.GetRegisterRcode       获取注册码（需 flag 参数）
User.GetBaseInfo            获取用户信息（含 ewmCode 二维码码、小区/楼层）
User.GetFuncList / GetMyFuncs  功能开关列表
User.GetRoomList            房间列表
User.ChangePassword         修改密码
User.ForgotPassword         找回密码
User.Authentication         实名认证
User.GetMembers / UpFace / DelFace  家庭成员与人脸
User.AccessLog              通行记录
```

**二维码 / 门禁**
```
Ajb.GetAjbQrCode            安全码二维码（住户通行二维码）
Version.SaveVisitorQr       保存访客二维码
Version.GetVisitorIndex     访客二维码首页信息
Version.SaveVisitorPwd      保存访客密码
UFace.VisitorAuditResult    访客审核
```

**梯控**
```
RoomCall.CallElevator       呼梯
Card.GetLiftRecords         乘梯记录
NewControl.*                门禁设备控制（IC卡/指纹/密码/人脸）
```

**其它**
```
Yun.GetYunToken / GetPasswdOpenDoor / GetShebeiList   云开门
Xiaoqu.*                    小区/楼栋/单元数据
BBS.* / Radio.* / Version.CheckUpdate / Version.AppFeedBack
```

### 1.4 二维码机制（关键）

- `ewm.php?p=<参数>` 实测返回标题为 **“访客二维码”** 的 HTML 页面；参数无效时显示“暂无信息”。
  → 说明 `p` 是二维码凭证的唯一标识，页面按它渲染二维码。
- 住户自己的二维码码来自 `User.GetBaseInfo` 返回的 `ewmCode` 字段（APK 内有 `EwmCodeBean`、`getEwmCode`、`checkIsOpenEWM`、`getEWMDateTime` 等模型与方法）。
- 二维码是否开启由功能开关控制：`isOpenEWM` / `ewm_open`、`isOpenFKEWM` / `fkewm_open`。
- 二维码有时效属性：`getEWMDateTime`。

### 1.5 Token 结构（硬编码样本）

APK 内发现一枚硬编码 token，解码后：
```json
{
  "Alg": "HS256",
  "Accid": "ed52b021200e44768d689ff32d03f74",
  "Appid": "d0285be649034a0296eafb0d8741a7ea",
  "Userid": "hbjb100001"
}
```
即 `base64url(header).base64url(HMAC-SHA256签名)` 结构，签名密钥未从 Java 层找到，很可能在 native 库或服务端。

### 1.6 请求签名

字符串池中存在 `sign`、`timestamp`、`nonce`、`salt`、`md5`、`sha1` 等参数名，说明部分接口带签名校验。

---

## 2. 实测记录（用你提供的账号）

| 请求 | 结果 |
|---|---|
| `?service=User.Login&userName=<正确手机号>&pwd=<密码>` | `code:7 验证码错误` |
| `?service=User.Login&userName=wronguser999&pwd=...` | `code:1 用户不存在` |
| `?service=User.GetRegisterRcode&phone=<手机号>&flag=1` | `该手机号已注册` |
| `?service=User.GetRegisterRcode&phone=<手机号>&flag=login` | `该手机号未注册` |
| `ewm.php?p=test123` | HTML 页面，显示“暂无信息” |

**结论**：
1. 账号（手机号）确实存在，`userName` 参数名正确。
2. 密码字段的真实参数名尚未确定（枚举的 pwd/password/Pwd 等均返回 code:7）。code:7 的文案“验证码错误”很可能是“账号或凭证校验失败”的统称，也可能确实需要额外的验证码/签名字段。
3. `flag=login` 与 `flag=1` 返回相反，说明登录体系可能与注册体系的账号标识不同。

> 说明：为避免触发风控，未对登录接口做高频枚举。

---

## 3. 待抓包确认的字段（重要）

要让我做的服务能“账号密码直接登录”，需要用抓包工具抓一次 APP 的真实登录请求，确认以下字段：

1. **登录请求的完整 URL 与全部 query 参数**（尤其密码字段名、是否有 sign/timestamp/nonce）
2. **登录成功响应的结构**（token 放在哪个字段）
3. **GetBaseInfo 的认证参数名**（token 用哪个字段传）
4. **GetBaseInfo 响应里楼层/ewmCode 的确切字段路径**

抓包工具推荐：
- 手机：HttpCanary（小黄鸟）/ Charles（配合证书）
- 电脑模拟器：Charles / mitmproxy
- 抓到后把请求 URL 和响应 JSON 发我，我把配置补齐即可，不需要改代码逻辑。

---

## 4. 已实现的替代方案

项目 `xmt-gateway` 已把这些做成了**配置项**，抓包后改 `config.toml` 即可生效，无需重编译：

- `p_password`：密码参数名
- `p_token`：认证 token 参数名
- `svc_*`：各业务 service 名
- `manual_token_mode`：如果账号密码登录暂时调不通，可改为 true，网页密码框直接填抓包得到的 Token 登录

---

## 5. 合规与安全提醒

- 该项目仅应访问**你自己合法拥有权限**的门禁/电梯，且部署在你自己的服务器上。
- 门禁/梯控属于物理安全系统。**不要把二维码页面或访客二维码公开给不受信任的人**。
- 服务默认要求访问密码（见 config.toml 的 `access_password`），请务必改成强密码。
- 严格保留访客二维码的上限：最长 24 小时、最多 6 次（已在代码中强制 clamp）。
- 逆向私有 API 可能违反服务条款，请自行评估；作者不对滥用后果负责。
