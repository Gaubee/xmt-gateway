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
  → DEX 定位表明该 URL 只被 `ShowVisitorQrcodeFragment$5.call()` 引用，即**访客二维码 WebView**，不是住户二维码来源；`p=1` 这类短码实测返回「暂无信息!」。
- 住户自己的二维码码来自登录响应的 `ewmCode` 字段（实测 `{mj:"", dy:"1"}`），APP 内对应 `EwmCodeBean`。
- **住户二维码由 APP 本地生成**：DEX 中确认使用 ZXing（`QRCodeWriter.encode` / `MessegeUtil` / `QRCodeUtil.createNewJT_000QRcodeMain` / `produceQRCodeForNewRule`），编码内容是按蓝牙协议拼接的字符串（`$` 开头、`*` 校验和、`\r\n` 结尾，含时间戳、MD5、异或），不是 `ewm.php` 网页地址，也不是单纯的 `dy` 值。
- 二维码是否开启由功能开关控制：`isOpenEWM` / `ewm_open`、`isOpenFKEWM` / `fkewm_open`、`isOnlyNewQrProtocol`（实测为 `1`）。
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

## 2. 登录接口已完全破解（2026-12-01 实测确认）

通过**正确解析 DEX Retrofit 注解**（`annotations_directory_item` 中 idx_diff 是 u4；`encoded_value`  STRING=0x17/ARRAY=0x1c/ANNOTATION=0x1d）+ 真实账号实测，登录接口已 100% 打通。

### 2.1 登录请求的准确定义

```
POST https://xmtapi.xiaomentong.cc/xiaomentong/server/Main/tikong/?service=User.Login
Content-Type: application/x-www-form-urlencoded       ← 是 POST 表单，不是 GET！

userName=手机号
passWd=密码              ← 字段名是 passWd（大写 W），不是 pwd/password
login_device=1           ← 关键！只有 1 才在响应里返回完整 info
imei=<设备标识>
code=                    ← 验证码字段，普通登录传空即可（不是真验证码）
lan=zh
token=
timestamp=
```

`AuthApiService.login` 的 8 个 `@Field` 参数经注解解析确认：`userName / passWd / login_device / imei / code / lan / token / timestamp`。

### 2.2 "验证码错误"code:7 的真正原因

之前一直返回 `code:7 验证码错误`，是**三个错误叠加**造成的误导性文案：

1. 用了 **GET**（正确是 POST 表单）
2. 密码字段名写成 `pwd`（正确是 `passWd`）
3. 缺 `login_device` 等必填字段

`code` 字段虽然叫"验证码"，但 APP 普通登录传**空值**即可——这解释了你说的"自己用 APP/小程序登录从没遇到验证码"。它只是接口预留字段，不是真的图形/短信验证码。

修正后实测：
| 请求 | 结果 |
|---|---|
| `POST ...&userName=<手机号>&passWd=<密码>&login_device=1...` | `code:0 Successful landing` + 完整 info |
| `login_device=1` 但 imei 与账号历史不符 | `code:4 MAC address has changed`（**警告但 info 仍完整返回**）|
| `userName=wronguser999` | `code:1 用户不存在` |

### 2.3 登录响应的完整结构（code:0 / code:4 时）

```
result.info = {
  id, phone, true_name, mac, imei,
  token: <服务端 token>,
  userAccessToken: <JWT eyJ...，用于后续接口>,
  xiaoqu_info: [ {                         ← 小区/房屋列表
    xiaoqu_name, menpai, fangjian,
    ewmCode: { mj: "<门禁码>", dy: "<电梯码>" },   ← 二维码码值
    lcqx, rlcqx, room_number_lcqx,         ← 楼层权限
    qrcodetime: "1440", qrcodenumber: "6", ← 时效(分钟)/次数，与 24h/6次吻合
    isQrDisplay, isOnlyNewQrProtocol, device_list, dt_list, ...
  } ]
}
```

会话同时通过 `Set-Cookie: PHPSESSID=...` 维持。

**关键简化**：用户信息和二维码码都在**登录响应里直接返回**，无需再调 `GetBaseInfo`（该接口在这套网关下返回 `code:2001 账户登录异常`，属于另一套认证体系）。

### 2.4 二维码

- `ewm.php?p=<code>` 是**访客二维码**渲染页（标题"访客二维码"），`p=1` 实测返回「暂无信息!」，并非可用短码
- 住户自己的动态电梯码走 `Ajb.GetAjbQrCode`，参数为 `appKey/communityCode/roomCode/startTime/endTime/doorCount/appSecret`；若小区 `IsAJB=0` 则未开通（实测该账号 `IsAJB=0`）
- 住户二维码实际由 APP 本地 ZXing 生成（见 1.4），当前网页版仅把 `ewmCode.dy` 原文编码，尚未复现完整协议

---

## 3. 其它已确认的 service（注解解析）

`AuthApiService`：`User.Login`、`User.CheckVerificationCode`、`User.GetRegisterRcode`、`User.ForgotPassword`、`User.AddMember`
`CommunityApiService`：`User.GetBaseInfo`（userId/imei/lan/token/timestamp）、`User.GetRoomList`
`MainApiService`：`Version.CheckUpdate`
`MyApiService`：`Ajb.GetAjbQrCode`、`Version.SaveVisitorQr`（xqId/xqName/menpai/visitorName/visitorPhone/begintime/endtime/yx_num/lcqx/visitorIndex/hostname/qrcode...）、`Card.AddUseLog`、`Yun.GetOpenLog` 等

全部接口的 `@Field` 参数名已可用 `apk_analysis/ann3.py` 重新导出。

---

## 4. 服务中的对应实现

`config.toml` 已按实测更新：`p_password="passWd"`、`login_device="1"`、`p_token="userAccessToken"`、新增 `imei/code/lan`。
登录成功后 info 缓存在服务端内存，`/api/qr` 直接读缓存（不再请求返回 2001 的接口）；返回前端的数据已脱敏，不含身份证号/token/原始字段。

---

## 5. 合规与安全提醒

- 该项目仅应访问**你自己合法拥有权限**的门禁/电梯，且部署在你自己的服务器上。
- 门禁/梯控属于物理安全系统。**不要把二维码页面或访客二维码公开给不受信任的人**。
- 服务默认要求访问密码（见 config.toml 的 `access_password`），请务必改成强密码。
- 严格保留访客二维码的上限：最长 24 小时、最多 6 次（已在代码中强制 clamp）。
- 逆向私有 API 可能违反服务条款，请自行评估；作者不对滥用后果负责。
