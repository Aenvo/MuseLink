# 安全策略 / Security Policy

## 支持的版本 / Supported Versions

安全修复仅针对最新发布的稳定版本提供。

Security updates are provided for the latest released version.

| 版本 / Version | 是否支持 / Supported |
| --- | --- |
| `0.6.x`（最新 / Latest） | ✅ |
| `< 0.6.0` | ❌ |

## 安全架构摘要 / Security Architecture Summary

- **官方自定义连接器接入，零账号接触 / Official custom connector, zero Muse account credentials**: 经 Muse 官方 Custom Connector 接入，不保存 Muse 账号、密码或登录会话，不模拟登录，也不调用非官方接口。
- **按暴露面可选零公网暴露 / Exposure-aware endpoints**: 支持仅 Tailnet 内网可达的 Tailscale Serve，以及需令牌鉴权的 Tailscale Funnel / Cloudflare 命名隧道。
- **文件句柄与敏感路径防护 / OS-handle & sensitive-path protection**: 读写均经打开后的 OS 内核句柄复核，默认屏蔽私钥、凭证目录、浏览器凭据库及 `remote-approval.json`。
- **三平台原生写受限命令沙箱 / Cross-platform write-restricted command sandboxes**: 命令执行默认关闭；开启后在 Windows（`WRITE_RESTRICTED` 受限令牌 + 工作区派生 SID + `.git` 守卫句柄）、Linux（优先 `bubblewrap`，不可用时回退内核原生 Landlock LSM ≥ 5.13）与 macOS（内置 Seatbelt / `sandbox-exec`）写受限沙箱中运行，锁定 `.git/hooks` 并剥离敏感环境变量；任一平台沙箱不可用时严格 fail-closed 拒绝执行，绝不静默降级无沙箱。
- **带外隔离远程审批 / Out-of-band remote approval (`/approval`)**: 默认关闭（404）；拒绝 `Authorization` 头，使 Muse `mfa_` 令牌与审批台 `HttpOnly; SameSite=Strict` 会话 Cookie（`mas_`）严格双向隔离；配对码仅存内存 3 分钟单次有效，所有写请求校验 `X-MuseLink-CSRF` + 同源头，支持 100,000 次迭代加盐独立 PIN 锁与 L1 令牌紧急停用，严禁远程扩大本机授权目录。
- **零持久化限时免审批 / Memory-only timed auto-approve**: 支持多令牌并发独立授权与多选精准收回；档位 2（沙箱内免审批）最长 7 天（超 24 小时须冷却 + 手打天数 + 远程 PIN 复核），档位 3（完全放行）严格维持单令牌单次开启且最长 24 小时；全部仅存内存，重启/更新/暂停/停用立即清空，全程双时钟到期校验并审计。

- **Windows x64 单窗口桌面协助（待发布） / Windows x64 single-window desktop assistance (unreleased)**。会话需由本机选窗批准。语义写操作逐条确认，每次批准仅能派发一次。收回令牌时，待批动作和活动会话随即失效。控件树超时或 Chromium 内容尚未就绪时，备用驱动仅返回获批窗口的只读标签，并受本机窗口身份校验约束。 The local user approves the target window. Each semantic write needs a separate approval that permits one dispatch. Revoking the token invalidates pending desktop actions and ends its session. On a control-tree timeout or an explicit Chromium not-ready result, the fallback driver returns read-only labels after the local window identity check.

  - 首次 Chromium 短探测不完整且没有明确超时或未就绪原因时，只允许一次主引擎重读；不完整树不用于授权备用读取或动作。Chromium 备用结果须包含驱动标记的可读正文范围证据。单次 observe 的读取链共享 12 秒预算。驱动进程挂起创建，加入不可逃逸的 KILL_ON_JOB_CLOSE JobObject 后才恢复；退出、超时或取消均回收后代。该 JobObject 管理生命周期，不授予或隔离额外文件权限。动作在恢复前消费批准；恢复结果不明时只核验结果，不重新派发。
  - An incomplete initial Chromium probe without an explicit timeout or not-ready cause permits one primary re-read, never fallback or action authorization from partial data. Chromium fallback requires driver-marked readable web-content evidence. Each observe shares a 12-second read budget. Drivers are created suspended and resumed only after joining a non-breakaway KILL_ON_JOB_CLOSE JobObject; exit, timeout, and cancellation reap descendants. This job manages process lifetime, not file permissions. A write consumes its approval before resume; uncertain resume permits verification only, not redispatch.

驱动以 `role_description=editor` 标记的代码编辑器控件保留文字观察，但不提供语义设值；控件值确认不等于应用模型更新或文件保存。 Code editor controls marked `role_description=editor` retain text observation without semantic value replacement; field-value confirmation does not establish an application-model update or a saved file.

## 报告安全漏洞 / Reporting a Vulnerability

**请勿通过公开 GitHub Issue 披露安全漏洞**，尤其是涉及权限边界绕过、路径逃逸、写受限沙箱绕过、远程审批会话/CSRF 绕过、令牌泄露或本地提权的问题。

请通过以下方式私下提交：

- 使用本仓库的 [GitHub Security Advisories](https://github.com/Aenvo/MuseLink/security/advisories/new)（推荐）提交私密漏洞报告。

提交报告时，请尽量提供：

1. 受影响的 MuseLink 版本与操作系统版本（Windows / Linux / macOS）。
2. 最小复现步骤、触发条件与预期/实际行为。
3. 请先脱敏真实令牌（`mfa_*`）、远程审批会话（`mas_*`）、隧道域名与个人文件路径。

收到报告后会尽快确认并在修复发布后协调公开说明。

---

**Please do not disclose security vulnerabilities in public GitHub Issues**, especially issues involving file access scope bypasses, symlink/junction escapes, write-restricted sandbox escapes, remote approval session/CSRF bypasses, token exposure, or local privilege escalation.

Please report vulnerabilities privately via:

- [GitHub Security Advisories](https://github.com/Aenvo/MuseLink/security/advisories/new) (preferred)

When submitting a report, please include:

1. Affected MuseLink version and OS version (Windows / Linux / macOS).
2. Minimal reproduction steps, prerequisites, and expected vs. actual behavior.
3. Redacted logs only — never include real `mfa_*` tokens, `mas_*` approval cookies, private tunnel hostnames, or sensitive personal paths.

We will acknowledge your report as soon as possible and coordinate disclosure once a fix is released.
