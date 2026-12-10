(function () {
  "use strict";

  const I18N = {
    "zh-CN": {
      subtitle: "跨设备远程审批控制台",
      hostPrefix: "被控电脑：",
      controllerPrefix: "主控方：",
      renamePrompt: "修改这台审批设备（当前浏览器）在被控电脑列表里的显示名称：",
      renameSaved: "当前审批设备名称已同步刷新到被控电脑。",
      connLive: "监听中",
      connRetry: "重连中...",
      expTailnet: "Tailnet 内网",
      expPublic: "公网 HTTPS",
      expLocal: "本地连接",
      notifyOff: "开启提醒",
      notifyOn: "提醒已开",
      logout: "退出并解绑",
      pairTitle: "配对审批设备",
      pairDesc: "在目标受控电脑的 MuseLink「文件权限 → 远程审批」中生成一次性配对码并输入（3分钟有效）。",
      pairCodeLabel: "配对码",
      pairDeviceLabel: "本机设备名",
      pairSubmit: "验证并绑定此浏览器",
      pairNote: "安全提示：本页面与 Muse 令牌完全隔离，仅用于人工审批与紧急停用，Muse 无法访问或篡改。",
      pendingTitle: "待审批请求",
      pendingSub: "需要确认的命令和逐条桌面操作会显示在这里。",
      pendingEmpty: "暂无待审批请求。",
      recentTitle: "最近命令执行",
      recentSub: "展示最近 30 条本机命令执行状态与审批来源（仅内存留存）。",
      recentEmpty: "暂无命令执行记录。",
      pagePrev: "上一页",
      pageNext: "下一页",
      pageSummary: "第 {0}/{1} 页 · 共 {2} 条",
      timedTitle: "允许 Muse 自动执行",
      timedBadge: "无需审批",
      timedSub: "远程期间可为单个 Muse 令牌临时放宽审批。",
      timedEmpty: "当前未开启任何自动执行授权。",
      sessionsTitle: "允许目录 4 小时授权",
      sessionsSub: "曾点击「允许此目录 4 小时」的沙箱内会话授权。",
      sessionsRevokeAll: "全部撤销",
      sessionsEmpty: "暂无活跃的 4 小时目录授权。",
      tokensTitle: "紧急停用 Muse",
      tokensSub: "发现异常时可一键停用 Muse 并中止其全部命令；停用后需在被控电脑的 MuseLink「连接」页重新启用。",
      tokensEmpty: "暂无 Muse 专用令牌。",
      btnDeny: "拒绝",
      btnAllowOnce: "仅允许本次",
      btnAllowSession: "允许此目录 4 小时",
      btnRevoke: "收回授权",
      btnDisableToken: "停用",
      tokenDisabled: "已停用",
      riskAlways: "高风险",
      riskSession: "中风险",
      riskAuto: "低风险",
      tagUnsandboxed: "非沙箱",
      tagSandboxed: "沙箱内",
      modeDirect: "直调程序",
      pinPlaceholder: "请输入高风险确认密码",
      expiresIn: "剩余",
      museLabel: "发起请求的 Muse",
      cwdLabel: "工作目录",
      cmdLabel: "执行命令",
      copiedCmd: "命令已复制。",
      copyFailed: "复制失败，请手动选中复制。",
      bannerFull: "高风险完全免审批进行中",
      bannerSandbox: "沙箱内免审批进行中",
      bannerKillBtn: "立即收回并中止",
      tierFullShort: "完全放行",
      tierSandboxShort: "沙箱内免审批",
      tmTitleFull: "要开启完全放行吗？",
      tmTitleSandbox: "要开启沙箱内限时免审批吗？",
      tmLeadFull: "选定的 Muse 令牌将在限定时间内直接运行高风险与非沙箱命令。",
      tmLeadSandbox: "选定的 Muse 令牌将在限定时间内自动放行沙箱内的中低风险命令；高风险与非沙箱命令仍需人工审批。",
      tmTokenLabel: "Muse 令牌",
      tmTierLabel: "自动执行档位",
      tmTierSandbox: "沙箱内免审批",
      tmTierFull: "完全放行",
      tmDurationLabel: "限时时长",
      tmPreset15: "15 分钟",
      tmPreset30: "30 分钟",
      tmPreset60: "60 分钟",
      tmCustomBtn: "自定义小时",
      tmHoursUnit: "小时（1–24，上限 24 小时）",
      tmCap1TitleFull: "跳出写受限沙箱",
      tmCap1TitleSandbox: "限定在写受限沙箱内",
      tmCap1DescFull: "允许命令突破项目目录限制，以当前系统账户权限修改或删除本机任意可写位置的文件",
      tmCap1DescSandbox: "写入仍被锁死在当前授权项目目录与临时目录内；跳出沙箱或触碰敏感目录依然会弹窗确认",
      tmCap2TitleFull: "高危命令与系统变更",
      tmCap2TitleSandbox: "开发工具与只读系统诊断",
      tmCap2DescFull: "无需逐次确认即可执行受控 Shell 脚本、修改系统配置与服务、强制删除或推送代码",
      tmCap2DescSandbox: "自动放行沙箱内的脚本、依赖安装及只读诊断（查事件日志、驱动、服务状态），高危修改仍需确认",
      tmCap3TitleFull: "网络访问与本机数据读取",
      tmCap3TitleSandbox: "网络请求与高危拦截",
      tmCap3DescFull: "命令可访问外部网络、下载并运行远端脚本，且可读取当前系统账户有权限查看的本机文件",
      tmCap3DescSandbox: "可在沙箱内发起常规依赖下载或联网请求，但远端下载即执行等高危行为仍会拦截确认",
      tmDisclaimer: "风险与免责声明：这会带来敏感数据丢失或泄露、提示注入（Prompt Injection）被利用等高危风险。官方强烈不建议设定长时间无人值守免审批；授权仅存内存且随时可一键收回，开启后产生的一切后果由您自行承担。",
      tmDisclaimerLink: "风险与免责声明",
      tmAckFull: "我已充分理解 {0}，并愿意自行承担后果",
      tmAckSandbox: "我已了解沙箱免审批范围，确认开启",
      tmPinLabel: "高风险确认密码",
      tmLongConfirmLabel: "超过 4 小时的完全放行需二次确认：请输入时长数字「{0}」",
      tmLongConfirmPlaceholder: "输入 {0}",
      tmCancel: "取消",
      tmConfirm: "确认开启",
      tmConfirmCountdown: "确认（{0}s）",
      tmNoExecToken: "暂无具备命令执行权限的已启用 Muse 令牌",
      sessionExpired: "已过期",
      btnDismiss: "清除",
      errInvalidCode: "配对码无效或已过期，请在目标电脑重新生成。",
      errPairingLocked: "连续尝试失败过多，配对已锁定（剩余 {0} 秒）且原配对码已作废。",
      errRateLimited: "请求过于频繁，请稍后再试。",
      errDeviceLimit: "已达最大绑定设备数量（16 台），请先在目标电脑移除旧设备。",
      errPinRequired: "此高风险操作需要输入高风险确认密码。",
      errPinInvalid: "高风险确认密码不正确。",
      errPinLocked: "密码连续错误过多，已临时锁定 5 分钟。",
      errSaveFailed: "本机保存失败，会话仍有效，请重试。",
      errGeneric: "操作失败：",
      toastApproved: "已处理审批决定。",
      toastTimedOn: "已开启限时免审批窗口。",
      toastTimedOff: "已收回限时免审批并中止运行中命令。",
      toastSessionsOff: "已撤销目录 4 小时授权。",
      toastTokenDisabled: "已停用该 Muse 并中止其命令。",
      toastRevoked: "当前审批设备会话已被撤销，请重新配对。",
      notifyTitle: "MuseLink 待审批命令",
      tags: {
        sensitive_path: "涉及敏感目录",
        unsandboxed: "跳出写受限沙箱",
        shell_powershell: "PowerShell 脚本",
        shell_cmd: "cmd 命令行",
        shell_sh: "sh 脚本",
        shell_bash: "Bash 脚本",
        shell_zsh: "Zsh 脚本",
        system_diag_readonly: "只读系统诊断",
        system_admin_tool: "系统管理工具",
        obfuscated_command: "混淆命令",
        download_cradle: "下载即执行",
        remote_force_push: "强制推送远端",
        remote_push: "推送远端",
        remote_mutation: "修改远端配置",
        destructive_git: "高风险 Git 操作",
        destructive_delete: "递归或强制删除",
        git_config_override: "覆盖 Git 配置",
        package_mutation: "变更依赖包",
        inline_script: "内联脚本",
        path_escape_attempt: "跨目录路径",
        custom_command: "白名单外命令",
      },
      statuses: {
        awaiting_approval: "待审批",
        running: "运行中",
        completed: "成功",
        exited_nonzero: "异常退出",
        failed: "失败",
        denied: "已拒绝",
        timed_out: "超时",
        cancelled: "已取消",
        expired: "已过期",
      },
      desktopAction: "单次桌面操作",
      desktopExpected: "预期显示的文字",
      desktopClick: "点击",
      desktopSet: "设值",
      desktopCheck: "勾选",
      desktopUncheck: "取消勾选",
    },
    en: {
      subtitle: "Cross-device approval console",
      hostPrefix: "Target PC: ",
      controllerPrefix: "Controller: ",
      renamePrompt: "Rename this approval device (shown in the target PC's device list):",
      renameSaved: "Device name synced to the target PC.",
      connLive: "Listening",
      connRetry: "Reconnecting...",
      expTailnet: "Tailnet Private",
      expPublic: "Public HTTPS",
      expLocal: "Local",
      notifyOff: "Enable Alerts",
      notifyOn: "Alerts On",
      logout: "Sign Out & Unbind",
      pairTitle: "Pair Approval Device",
      pairDesc: "Generate a one-time pairing code in MuseLink on the target PC (File Access → Remote Approval) and enter it below (valid for 3 minutes).",
      pairCodeLabel: "Pairing Code",
      pairDeviceLabel: "Device Name",
      pairSubmit: "Verify & Bind Browser",
      pairNote: "Security notice: This page is isolated from Muse tokens and can only approve commands or trigger emergency stops. Muse cannot access or tamper with it.",
      pendingTitle: "Pending approvals",
      pendingSub: "Commands and individual desktop actions that need approval appear here.",
      pendingEmpty: "No pending approvals.",
      recentTitle: "Recent Executions",
      recentSub: "Shows the last 30 local command executions and approval sources (memory-only).",
      recentEmpty: "No recent command executions.",
      pagePrev: "Prev",
      pageNext: "Next",
      pageSummary: "Page {0}/{1} · {2} total",
      timedTitle: "Allow Muse Auto-Execution",
      timedBadge: "No Approval",
      timedSub: "Temporarily relax approval for a single Muse token while remote.",
      timedEmpty: "No active auto-execution grants.",
      sessionsTitle: "4-Hour Folder Grants",
      sessionsSub: "Sandboxed directory sessions approved via \"Allow Folder 4h\".",
      sessionsRevokeAll: "Revoke All",
      sessionsEmpty: "No active 4-hour folder grants.",
      tokensTitle: "Emergency Disable Muse",
      tokensSub: "Disable a Muse token and abort its commands immediately. Re-enable it in MuseLink's Connection page on the target PC.",
      tokensEmpty: "No Muse tokens found.",
      btnDeny: "Deny",
      btnAllowOnce: "Allow Once",
      btnAllowSession: "Allow Folder 4h",
      btnRevoke: "Revoke",
      btnDisableToken: "Disable",
      tokenDisabled: "Disabled",
      riskAlways: "High Risk",
      riskSession: "Medium Risk",
      riskAuto: "Low Risk",
      tagUnsandboxed: "Unsandboxed",
      tagSandboxed: "Sandboxed",
      modeDirect: "Direct",
      pinPlaceholder: "Enter high-risk password",
      expiresIn: "Left",
      museLabel: "Requesting Muse",
      cwdLabel: "Working Directory",
      cmdLabel: "Command",
      copiedCmd: "Command copied.",
      copyFailed: "Copy failed. Please copy manually.",
      bannerFull: "Full Auto-Approve Active",
      bannerSandbox: "Sandbox Auto-Approve Active",
      bannerKillBtn: "Revoke & Abort Now",
      tierFullShort: "Full Access",
      tierSandboxShort: "Sandbox Auto",
      tmTitleFull: "Enable Full Auto-Approve?",
      tmTitleSandbox: "Enable Sandbox Auto-Approve?",
      tmLeadFull: "The selected Muse token will directly run high-risk and unsandboxed commands for the selected duration.",
      tmLeadSandbox: "The selected Muse token will auto-approve low/medium sandboxed commands; high-risk and unsandboxed commands still require manual approval.",
      tmTokenLabel: "Muse Token",
      tmTierLabel: "Auto-Execution Tier",
      tmTierSandbox: "Sandbox Auto",
      tmTierFull: "Full Access",
      tmDurationLabel: "Duration",
      tmPreset15: "15 min",
      tmPreset30: "30 min",
      tmPreset60: "60 min",
      tmCustomBtn: "Custom Hours",
      tmHoursUnit: "hours (1–24 max)",
      tmCap1TitleFull: "Escape write-restricted sandbox",
      tmCap1TitleSandbox: "Stays inside write-restricted sandbox",
      tmCap1DescFull: "Commands may leave the project folder and modify or delete any file writable by your OS user account",
      tmCap1DescSandbox: "Writes remain locked to the authorized project folder and temp dir; unsandboxed or sensitive-path requests still prompt",
      tmCap2TitleFull: "High-risk commands & system changes",
      tmCap2TitleSandbox: "Dev tools & read-only diagnostics",
      tmCap2DescFull: "Run shell scripts, modify system configuration/services, force-delete files, or push code without per-command prompts",
      tmCap2DescSandbox: "Auto-approve sandboxed scripts, package installs, and read-only diagnostics (event logs, drivers, services); high-risk changes still prompt",
      tmCap3TitleFull: "Network access & host file reads",
      tmCap3TitleSandbox: "Network requests & high-risk checks",
      tmCap3DescFull: "Commands can reach external networks, download and run remote scripts, and read any local files accessible to your OS user account",
      tmCap3DescSandbox: "Standard package downloads and network requests run inside the sandbox, while remote download-and-execute chains still prompt",
      tmDisclaimer: "Disclaimer: This introduces serious risks including sensitive data loss/exposure and prompt injection abuse. Unattended long-duration auto-approve is strongly discouraged; grants are memory-only and you assume full responsibility for any consequences.",
      tmDisclaimerLink: "Risks & Disclaimer",
      tmAckFull: "I fully understand the {0} and accept all consequences",
      tmAckSandbox: "I understand the sandbox auto-approve scope and confirm",
      tmPinLabel: "High-Risk Confirmation Password",
      tmLongConfirmLabel: "Full auto-approve over 4h requires confirmation: type \"{0}\"",
      tmLongConfirmPlaceholder: "Type {0}",
      tmCancel: "Cancel",
      tmConfirm: "Confirm",
      tmConfirmCountdown: "Confirm ({0}s)",
      tmNoExecToken: "No enabled Muse token with command execution permission",
      sessionExpired: "Expired",
      btnDismiss: "Dismiss",
      errInvalidCode: "Invalid or expired pairing code. Generate a new one on the target host.",
      errPairingLocked: "Too many failed attempts. Pairing is locked ({0}s remaining) and the code was invalidated.",
      errRateLimited: "Too many requests. Please try again shortly.",
      errDeviceLimit: "Device limit (16) reached. Remove an old device on the target host first.",
      errPinRequired: "High-risk confirmation password is required.",
      errPinInvalid: "Incorrect confirmation password.",
      errPinLocked: "Too many invalid password attempts. Locked for 5 minutes.",
      errSaveFailed: "Could not save changes on the host; session is still active. Please retry.",
      errGeneric: "Action failed: ",
      toastApproved: "Approval decision submitted.",
      toastTimedOn: "Timed auto-approve enabled.",
      toastTimedOff: "Timed auto-approve revoked and running jobs aborted.",
      toastSessionsOff: "4-hour folder grant revoked.",
      toastTokenDisabled: "Muse disabled and running commands aborted.",
      toastRevoked: "This browser session was revoked. Please pair again.",
      notifyTitle: "MuseLink Command Approval Needed",
      tags: {
        sensitive_path: "Sensitive Path",
        unsandboxed: "Unsandboxed",
        shell_powershell: "PowerShell Script",
        shell_cmd: "cmd Shell",
        shell_sh: "sh Script",
        shell_bash: "Bash Script",
        shell_zsh: "Zsh Script",
        system_diag_readonly: "Read-only Diagnostics",
        system_admin_tool: "Admin Tool",
        obfuscated_command: "Obfuscated",
        download_cradle: "Download & Execute",
        remote_force_push: "Force Push",
        remote_push: "Remote Push",
        remote_mutation: "Remote Config",
        destructive_git: "Destructive Git",
        destructive_delete: "Force Delete",
        git_config_override: "Git Config Override",
        package_mutation: "Package Install",
        inline_script: "Inline Script",
        path_escape_attempt: "Cross-Folder Path",
        custom_command: "Custom Command",
      },
      statuses: {
        awaiting_approval: "Pending",
        running: "Running",
        completed: "Success",
        exited_nonzero: "Exited",
        failed: "Failed",
        denied: "Denied",
        timed_out: "Timed out",
        cancelled: "Cancelled",
        expired: "Expired",
      },
      desktopAction: "Single desktop action",
      desktopExpected: "Expected text on screen",
      desktopClick: "Click",
      desktopSet: "Set value",
      desktopCheck: "Check",
      desktopUncheck: "Uncheck",
    },
    ja: {
      subtitle: "デバイス間リモート承認コンソール",
      hostPrefix: "対象 PC：",
      controllerPrefix: "操作端末：",
      renamePrompt: "この承認端末の表示名を変更（対象 PC の一覧に即時反映されます）：",
      renameSaved: "承認端末名を対象 PC へ同期しました。",
      connLive: "監視中",
      connRetry: "再接続中...",
      expTailnet: "Tailnet 内網",
      expPublic: "パブリック HTTPS",
      expLocal: "ローカル接続",
      notifyOff: "通知を有効化",
      notifyOn: "通知オン",
      logout: "終了して解除",
      pairTitle: "承認デバイスをペアリング",
      pairDesc: "対象 PC の MuseLink「ファイル権限 → リモート承認」でワンタイムペアリングコードを生成して入力してください（3 分間有効）。",
      pairCodeLabel: "ペアリングコード",
      pairDeviceLabel: "この端末の名前",
      pairSubmit: "検証してこのブラウザをバインド",
      pairNote: "セキュリティ案内：この画面は Muse トークンと完全に分離されており、手動承認と緊急停止のみに使用されます。Muse からアクセスや改ざんはできません。",
      pendingTitle: "承認待ちのリクエスト",
      pendingSub: "承認が必要なコマンドと個別のデスクトップ操作がここに表示されます。",
      pendingEmpty: "承認待ちのリクエストはありません。",
      recentTitle: "最近のコマンド実行",
      recentSub: "直近 30 件の実行状態と承認元を表示します（メモリ内のみ保持）。",
      recentEmpty: "実行履歴はありません。",
      pagePrev: "前へ",
      pageNext: "次へ",
      pageSummary: "{0}/{1} ページ · 全 {2} 件",
      timedTitle: "Muse 自動実行を許可",
      timedBadge: "承認不要",
      timedSub: "リモート操作中、特定の Muse トークンに対して一時的に承認を緩和できます。",
      timedEmpty: "現在有効な自動実行許可はありません。",
      sessionsTitle: "フォルダ 4 時間許可",
      sessionsSub: "「このフォルダを 4 時間許可」で付与されたサンドボックス内セッションです。",
      sessionsRevokeAll: "すべて取消",
      sessionsEmpty: "有効な 4 時間フォルダ許可はありません。",
      tokensTitle: "Muse 緊急停止",
      tokensSub: "異常時はワンクリックで Muse を無効化し実行中コマンドを中断できます。再有効化は対象 PC の「接続」ページから行います。",
      tokensEmpty: "Muse トークンがありません。",
      btnDeny: "拒否",
      btnAllowOnce: "今回のみ許可",
      btnAllowSession: "このフォルダを 4 時間許可",
      btnRevoke: "許可を取り消す",
      btnDisableToken: "停止",
      tokenDisabled: "停止済み",
      riskAlways: "高リスク",
      riskSession: "中リスク",
      riskAuto: "低リスク",
      tagUnsandboxed: "非サンドボックス",
      tagSandboxed: "サンドボックス内",
      modeDirect: "直接実行",
      pinPlaceholder: "高リスク確認パスワードを入力",
      expiresIn: "残り",
      museLabel: "要求元の Muse",
      cwdLabel: "作業ディレクトリ",
      cmdLabel: "実行コマンド",
      copiedCmd: "コマンドをコピーしました。",
      copyFailed: "コピーに失敗しました。手動でコピーしてください。",
      bannerFull: "完全許可が有効です",
      bannerSandbox: "サンドボックス自動承認が有効です",
      bannerKillBtn: "今すぐ取り消して中断",
      tierFullShort: "完全許可",
      tierSandboxShort: "サンドボックス自動",
      tmTitleFull: "完全許可を有効にしますか？",
      tmTitleSandbox: "サンドボックス内一時自動承認を有効にしますか？",
      tmLeadFull: "選択した Muse トークンは指定時間内、高リスクおよび非サンドボックスコマンドを直接実行します。",
      tmLeadSandbox: "選択した Muse トークンは指定時間内、サンドボックス内の中低リスクコマンドを自動許可します。高リスク・非サンドボックスは引き続き手動確認が必要です。",
      tmTokenLabel: "Muse トークン",
      tmTierLabel: "自動実行レベル",
      tmTierSandbox: "サンドボックス自動",
      tmTierFull: "完全許可",
      tmDurationLabel: "有効時間",
      tmPreset15: "15 分",
      tmPreset30: "30 分",
      tmPreset60: "60 分",
      tmCustomBtn: "時間指定",
      tmHoursUnit: "時間（1–24、上限 24 時間）",
      tmCap1TitleFull: "書き込み制限サンドボックス外での実行",
      tmCap1TitleSandbox: "書き込み制限サンドボックス内に限定",
      tmCap1DescFull: "プロジェクトフォルダー外のファイルも、現在の OS アカウント権限で変更・削除できます",
      tmCap1DescSandbox: "書き込みは許可済みプロジェクトと一時フォルダーに限定され、非サンドボックスや機密領域は引き続き確認が出ます",
      tmCap2TitleFull: "高リスクコマンドとシステム変更",
      tmCap2TitleSandbox: "開発ツールと読み取り専用診断",
      tmCap2DescFull: "シェルスクリプト、システム設定・サービス変更、強制削除やコードプッシュを確認なしで実行します",
      tmCap2DescSandbox: "サンドボックス内のスクリプト・依存関係導入・読み取り専用診断を自動許可し、高リスク変更は引き続き確認します",
      tmCap3TitleFull: "外部通信とローカルデータ読み取り",
      tmCap3TitleSandbox: "通常のネットワーク通信と高リスク確認",
      tmCap3DescFull: "外部ネットワークへの接続やリモートスクリプト実行ができ、現在の OS アカウントが読めるローカルファイルにもアクセスできます",
      tmCap3DescSandbox: "通常のパッケージ取得や通信はサンドボックス内で許可し、ダウンロード即実行などの高リスク操作は引き続き確認します",
      tmDisclaimer: "免責事項：機密データの消失・漏えいやプロンプトインジェクション悪用のリスクがあります。長時間の無人自動承認は非推奨であり、有効化に伴う一切の結果はご自身の責任となります。",
      tmDisclaimerLink: "リスクと免責事項",
      tmAckFull: "{0}を十分に理解し、自己責任で有効化します",
      tmAckSandbox: "サンドボックス自動承認の範囲を理解し、有効化します",
      tmPinLabel: "高リスク確認パスワード",
      tmLongConfirmLabel: "4 時間を超える完全許可は追加確認が必要です：時間数「{0}」を入力してください",
      tmLongConfirmPlaceholder: "{0} を入力",
      tmCancel: "キャンセル",
      tmConfirm: "有効化",
      tmConfirmCountdown: "確認（{0}s）",
      tmNoExecToken: "コマンド実行権限を持つ有効な Muse トークンがありません",
      sessionExpired: "期限切れ",
      btnDismiss: "クリア",
      errInvalidCode: "ペアリングコードが無効または期限切れです。",
      errPairingLocked: "失敗回数が上限に達しました。あと {0} 秒間ロックされコードは無効化されました。",
      errRateLimited: "リクエストが多すぎます。しばらく待ってから再試行してください。",
      errDeviceLimit: "最大登録端末数（16 台）に達しています。",
      errPinRequired: "この高リスク操作には高リスク確認パスワードが必要です。",
      errPinInvalid: "確認パスワードが正しくありません。",
      errPinLocked: "パスワード誤入力が多すぎるため 5 分間ロックされました。",
      errSaveFailed: "ホスト側で保存できなかったためセッションは有効なままです。再試行してください。",
      errGeneric: "操作に失敗しました：",
      toastApproved: "承認結果を送信しました。",
      toastTimedOn: "期限付き自動承認を開始しました。",
      toastTimedOff: "期限付き自動承認を取り消し、実行中コマンドを中断しました。",
      toastSessionsOff: "4 時間フォルダ許可を取り消しました。",
      toastTokenDisabled: "Muse を停止し実行中コマンドを中断しました。",
      toastRevoked: "このブラウザの承認セッションは取り消されました。",
      notifyTitle: "MuseLink コマンド承認が必要です",
      tags: {
        sensitive_path: "機密ディレクトリ",
        unsandboxed: "非サンドボックス",
        shell_powershell: "PowerShell スクリプト",
        shell_cmd: "cmd コマンド",
        shell_sh: "sh スクリプト",
        shell_bash: "Bash スクリプト",
        shell_zsh: "Zsh スクリプト",
        system_diag_readonly: "読み取り専用診断",
        system_admin_tool: "システム管理ツール",
        obfuscated_command: "難読化コマンド",
        download_cradle: "ダウンロード即実行",
        remote_force_push: "強制プッシュ",
        remote_push: "リモートプッシュ",
        remote_mutation: "リモート設定変更",
        destructive_git: "高リスク Git 操作",
        destructive_delete: "再帰・強制削除",
        git_config_override: "Git 設定上書き",
        package_mutation: "パッケージ変更",
        inline_script: "インラインスクリプト",
        path_escape_attempt: "フォルダ横断パス",
        custom_command: "許可外コマンド",
      },
      statuses: {
        awaiting_approval: "承認待ち",
        running: "実行中",
        completed: "成功",
        exited_nonzero: "異常終了",
        failed: "失敗",
        denied: "拒否",
        timed_out: "タイムアウト",
        cancelled: "中断",
        expired: "期限切れ",
      },
      desktopAction: "デスクトップ操作を 1 回実行",
      desktopExpected: "表示される予定のテキスト",
      desktopClick: "クリック",
      desktopSet: "値を設定",
      desktopCheck: "オンにする",
      desktopUncheck: "オフにする",
    },
    ko: {
      subtitle: "기기 간 원격 승인 콘솔",
      hostPrefix: "대상 PC: ",
      controllerPrefix: "제어 기기: ",
      renamePrompt: "이 승인 기기의 표시 이름을 변경합니다(대상 PC 목록에 즉시 반영됨):",
      renameSaved: "승인 기기 이름이 대상 PC에 동기화되었습니다.",
      connLive: "대기 중",
      connRetry: "재연결 중...",
      expTailnet: "Tailnet 사설망",
      expPublic: "공용 HTTPS",
      expLocal: "로컬 연결",
      notifyOff: "알림 켜기",
      notifyOn: "알림 켜짐",
      logout: "종료 및 해제",
      pairTitle: "승인 기기 페어링",
      pairDesc: "대상 PC의 MuseLink「파일 권한 → 원격 승인」에서 일회용 페어링 코드를 생성해 입력하세요(3분 유효).",
      pairCodeLabel: "페어링 코드",
      pairDeviceLabel: "이 기기 이름",
      pairSubmit: "인증 및 브라우저 연결",
      pairNote: "보안 안내: 이 페이지는 Muse 토큰과 완전히 격리되어 수동 승인 및 긴급 중지에만 사용되며 Muse가 접근하거나 변조할 수 없습니다.",
      pendingTitle: "승인 대기 요청",
      pendingSub: "승인이 필요한 명령과 개별 데스크톱 작업이 여기에 표시됩니다.",
      pendingEmpty: "승인 대기 요청이 없습니다.",
      recentTitle: "최근 명령 실행",
      recentSub: "최근 30건의 로컬 명령 실행 상태와 승인 출처를 표시합니다(메모리 전용).",
      recentEmpty: "최근 실행 기록이 없습니다.",
      pagePrev: "이전",
      pageNext: "다음",
      pageSummary: "{0}/{1} 페이지 · 총 {2}건",
      timedTitle: "Muse 자동 실행 허용",
      timedBadge: "승인 불필요",
      timedSub: "원격 작업 중 단일 Muse 토큰의 승인을 일시 완화할 수 있습니다.",
      timedEmpty: "활성화된 자동 실행 권한이 없습니다.",
      sessionsTitle: "폴더 4시간 허용",
      sessionsSub: "「이 폴더 4시간 허용」으로 부여된 샌드박스 내 세션 권한입니다.",
      sessionsRevokeAll: "모두 철회",
      sessionsEmpty: "활성 4시간 폴더 권한이 없습니다.",
      tokensTitle: "Muse 긴급 비활성화",
      tokensSub: "이상 징후 시 원클릭으로 Muse를 비활성화하고 모든 명령을 중단합니다. 다시 켜려면 대상 PC의「연결」페이지에서 재활성화하세요.",
      tokensEmpty: "Muse 전용 토큰이 없습니다.",
      btnDeny: "거부",
      btnAllowOnce: "이번만 허용",
      btnAllowSession: "이 폴더 4시간 허용",
      btnRevoke: "권한 회수",
      btnDisableToken: "비활성화",
      tokenDisabled: "비활성화됨",
      riskAlways: "고위험",
      riskSession: "중위험",
      riskAuto: "저위험",
      tagUnsandboxed: "비샌드박스",
      tagSandboxed: "샌드박스 내",
      modeDirect: "직접 실행",
      pinPlaceholder: "고위험 확인 비밀번호 입력",
      expiresIn: "남은 시간",
      museLabel: "요청한 Muse",
      cwdLabel: "작업 디렉터리",
      cmdLabel: "실행 명령",
      copiedCmd: "명령을 복사했습니다.",
      copyFailed: "복사에 실패했습니다. 직접 복사해 주세요.",
      bannerFull: "전체 자동 허용 활성 중",
      bannerSandbox: "샌드박스 자동 허용 활성 중",
      bannerKillBtn: "즉시 회수 및 중단",
      tierFullShort: "전체 허용",
      tierSandboxShort: "샌드박스 자동",
      tmTitleFull: "전체 허용을 켜시겠습니까?",
      tmTitleSandbox: "샌드박스 내 시간 제한 자동 승인을 켜시겠습니까?",
      tmLeadFull: "선택한 Muse 토큰이 지정 시간 동안 고위험 및 비샌드박스 명령을 바로 실행합니다.",
      tmLeadSandbox: "선택한 Muse 토큰이 지정 시간 동안 샌드박스 내 중·저위험 명령을 자동 승인합니다. 고위험·비샌드박스는 계속 수동 확인이 필요합니다.",
      tmTokenLabel: "Muse 토큰",
      tmTierLabel: "자동 실행 단계",
      tmTierSandbox: "샌드박스 자동",
      tmTierFull: "전체 허용",
      tmDurationLabel: "제한 시간",
      tmPreset15: "15분",
      tmPreset30: "30분",
      tmPreset60: "60분",
      tmCustomBtn: "직접 입력(시간)",
      tmHoursUnit: "시간 (1–24, 최대 24시간)",
      tmCap1TitleFull: "쓰기 제한 샌드박스 해제",
      tmCap1TitleSandbox: "쓰기 제한 샌드박스 내부로 제한",
      tmCap1DescFull: "프로젝트 폴더 제한을 벗어나 현재 시스템 계정이 쓸 수 있는 모든 위치의 파일을 수정·삭제할 수 있습니다",
      tmCap1DescSandbox: "쓰기는 허용된 프로젝트 폴더와 임시 폴더로 고정되며, 비샌드박스나 민감 경로 접근은 계속 확인 팝업이 뜹니다",
      tmCap2TitleFull: "고위험 명령 및 시스템 변경",
      tmCap2TitleSandbox: "개발 도구 및 읽기 전용 진단",
      tmCap2DescFull: "매번 확인 없이 셸 스크립트 실행, 시스템 설정·서비스 변경, 강제 삭제 및 코드 푸시를 수행합니다",
      tmCap2DescSandbox: "샌드박스 내 스크립트, 패키지 설치, 읽기 전용 진단을 자동 허용하며 고위험 변경은 계속 확인합니다",
      tmCap3TitleFull: "네트워크 접근 및 로컬 데이터 읽기",
      tmCap3TitleSandbox: "일반 네트워크 요청 및 고위험 차단",
      tmCap3DescFull: "외부 네트워크에 접속해 원격 스크립트를 다운로드·실행할 수 있으며, 현재 시스템 계정이 읽을 수 있는 로컬 파일에 접근할 수 있습니다",
      tmCap3DescSandbox: "샌드박스 내 일반 패키지 다운로드나 네트워크 요청은 허용하되 원격 다운로드 즉시 실행 등 고위험 동작은 계속 확인합니다",
      tmDisclaimer: "면책 고지: 민감 데이터 유실·유출 및 프롬프트 인젝션 악용 위험이 있습니다. 장시간 무인 자동 승인은 공식적으로 권장하지 않으며, 활성화로 인한 모든 결과는 사용자 책임입니다.",
      tmDisclaimerLink: "위험 및 면책 고지",
      tmAckFull: "{0}를 충분히 이해했으며 모든 결과를 스스로 감수합니다",
      tmAckSandbox: "샌드박스 자동 승인 범위를 이해했으며 켜기를 확인합니다",
      tmPinLabel: "고위험 확인 비밀번호",
      tmLongConfirmLabel: "4시간 초과 전체 허용은 추가 확인이 필요합니다: 시간 숫자 \"{0}\" 입력",
      tmLongConfirmPlaceholder: "{0} 입력",
      tmCancel: "취소",
      tmConfirm: "켜기 확인",
      tmConfirmCountdown: "확인 ({0}s)",
      tmNoExecToken: "명령 실행 권한이 있는 활성 Muse 토큰이 없습니다",
      sessionExpired: "만료됨",
      btnDismiss: "지우기",
      errInvalidCode: "페어링 코드가 잘못되었거나 만료되었습니다.",
      errPairingLocked: "실패 횟수 초과로 {0}초간 잠겼으며 기존 코드는 폐기되었습니다.",
      errRateLimited: "요청이 너무 많습니다. 잠시 후 다시 시도하세요.",
      errDeviceLimit: "최대 등록 기기 수(16대)에 도달했습니다.",
      errPinRequired: "이 고위험 작업에는 고위험 확인 비밀번호가 필요합니다.",
      errPinInvalid: "확인 비밀번호가 올바르지 않습니다.",
      errPinLocked: "비밀번호 오류 횟수 초과로 5분간 잠겼습니다.",
      errSaveFailed: "호스트에 저장하지 못해 세션이 유지되고 있습니다. 다시 시도하세요.",
      errGeneric: "작업 실패: ",
      toastApproved: "승인 결정을 전송했습니다.",
      toastTimedOn: "시간 제한 자동 승인이 켜졌습니다.",
      toastTimedOff: "시간 제한 자동 승인을 회수하고 실행 중인 명령을 중단했습니다.",
      toastSessionsOff: "4시간 폴더 권한을 철회했습니다.",
      toastTokenDisabled: "Muse를 비활성화하고 명령을 중단했습니다.",
      toastRevoked: "이 브라우저의 승인 세션이 회수되었습니다. 다시 페어링하세요.",
      notifyTitle: "MuseLink 명령 승인 필요",
      tags: {
        sensitive_path: "민감 디렉터리",
        unsandboxed: "비샌드박스",
        shell_powershell: "PowerShell 스크립트",
        shell_cmd: "cmd 명령줄",
        shell_sh: "sh 스크립트",
        shell_bash: "Bash 스크립트",
        shell_zsh: "Zsh 스크립트",
        system_diag_readonly: "읽기 전용 진단",
        system_admin_tool: "시스템 관리 도구",
        obfuscated_command: "난독화 명령",
        download_cradle: "다운로드 즉시 실행",
        remote_force_push: "강제 푸시",
        remote_push: "원격 푸시",
        remote_mutation: "원격 설정 변경",
        destructive_git: "고위험 Git 작업",
        destructive_delete: "재귀/강제 삭제",
        git_config_override: "Git 설정 덮어쓰기",
        package_mutation: "패키지 변경",
        inline_script: "인라인 스크립트",
        path_escape_attempt: "폴더 이탈 경로",
        custom_command: "사용자 지정 명령",
      },
      statuses: {
        awaiting_approval: "승인 대기",
        running: "실행 중",
        completed: "성공",
        exited_nonzero: "비정상 종료",
        failed: "실패",
        denied: "거부됨",
        timed_out: "시간 초과",
        cancelled: "중단됨",
        expired: "만료됨",
      },
      desktopAction: "일회성 데스크톱 작업",
      desktopExpected: "화면에 표시될 예상 텍스트",
      desktopClick: "클릭",
      desktopSet: "값 설정",
      desktopCheck: "선택",
      desktopUncheck: "선택 해제",
    },
  };

  function detectBrowserLang() {
    const candidates = Array.isArray(navigator && navigator.languages) && navigator.languages.length > 0
      ? navigator.languages
      : [(navigator && navigator.language) || ""];
    for (const item of candidates) {
      const raw = String(item || "").toLowerCase();
      if (raw.startsWith("zh")) return "zh-CN";
      if (raw.startsWith("ja")) return "ja";
      if (raw.startsWith("ko")) return "ko";
      if (raw.startsWith("en")) return "en";
    }
    return "en";
  }

  let lang = localStorage.getItem("ml_approval_lang") || detectBrowserLang();
  let appState = null;
  let csrfToken = "";
  let currentSeq = 0;
  let pollController = null;
  let pollRunning = false;
  let alertsEnabled = localStorage.getItem("ml_approval_alerts") === "1";
  let knownPendingIds = new Set();
  let toastTimer = null;
  const RECENT_PAGE_SIZE = 5;
  const SESSIONS_PAGE_SIZE = 5;
  let recentPage = 1;
  let sessionsPage = 1;

  // Timed modal state
  let modalTier = "sandbox";
  let modalPreset = "1800";
  let modalCountdownTimer = null;
  let modalCountdownLeft = 0;

  const $ = (id) => document.getElementById(id);

  function t() {
    return I18N[lang] || I18N["zh-CN"];
  }

  function svgEl(tag, attrs, children) {
    const el = document.createElementNS("http://www.w3.org/2000/svg", tag);
    for (const [k, v] of Object.entries(attrs || {})) {
      el.setAttribute(k, v);
    }
    for (const child of children || []) {
      el.append(child);
    }
    return el;
  }

  function createClockIcon() {
    return svgEl("svg", { viewBox: "0 0 24 24", width: "14", height: "14", fill: "none", stroke: "currentColor", "stroke-width": "2", "stroke-linecap": "round", "stroke-linejoin": "round", "aria-hidden": "true" }, [
      svgEl("circle", { cx: "12", cy: "12", r: "10" }),
      svgEl("polyline", { points: "12 6 12 12 16 14" }),
    ]);
  }

  function createCopyIcon() {
    return svgEl("svg", { viewBox: "0 0 24 24", width: "14", height: "14", fill: "none", stroke: "currentColor", "stroke-width": "2", "stroke-linecap": "round", "stroke-linejoin": "round", "aria-hidden": "true" }, [
      svgEl("rect", { width: "14", height: "14", x: "8", y: "8", rx: "2", ry: "2" }),
      svgEl("path", { d: "M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2" }),
    ]);
  }

  function createCheckIcon() {
    return svgEl("svg", { viewBox: "0 0 24 24", width: "14", height: "14", fill: "none", stroke: "#4ade80", "stroke-width": "2.2", "stroke-linecap": "round", "stroke-linejoin": "round", "aria-hidden": "true" }, [
      svgEl("path", { d: "M20 6 9 17l-5-5" }),
    ]);
  }

  function createWarnIcon() {
    return svgEl("svg", { viewBox: "0 0 24 24", width: "16", height: "16", fill: "none", stroke: "currentColor", "stroke-width": "2", "stroke-linecap": "round", "stroke-linejoin": "round", "aria-hidden": "true" }, [
      svgEl("path", { d: "m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3" }),
      svgEl("path", { d: "M12 9v4" }),
      svgEl("path", { d: "M12 17h.01" }),
    ]);
  }

  function createShieldIcon(isFull) {
    if (isFull) {
      return svgEl("svg", { viewBox: "0 0 24 24", width: "16", height: "16", fill: "none", stroke: "currentColor", "stroke-width": "2", "stroke-linecap": "round", "stroke-linejoin": "round", "aria-hidden": "true" }, [
        svgEl("path", { d: "m2 2 20 20" }),
        svgEl("path", { d: "M5 5a1 1 0 0 0-1 1v7c0 5 3.5 7.5 7.67 8.94a1 1 0 0 0 .67.01c2.35-.82 4.48-1.97 5.9-3.71" }),
        svgEl("path", { d: "M9.309 3.652A12.252 12.252 0 0 0 11.24 2.28a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1v7a9.784 9.784 0 0 1-.08 1.264" }),
      ]);
    }
    return svgEl("svg", { viewBox: "0 0 24 24", width: "16", height: "16", fill: "none", stroke: "currentColor", "stroke-width": "2", "stroke-linecap": "round", "stroke-linejoin": "round", "aria-hidden": "true" }, [
      svgEl("path", { d: "M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z" }),
      svgEl("path", { d: "m9 12 2 2 4-4" }),
    ]);
  }

  function formatDuration(msLeft, forceHours) {
    const totalSec = Math.max(0, Math.ceil(msLeft / 1000));
    const h = Math.floor(totalSec / 3600);
    const m = Math.floor((totalSec % 3600) / 60);
    const s = totalSec % 60;
    const pad = (n) => String(n).padStart(2, "0");
    return forceHours || h > 0 ? `${pad(h)}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
  }

  function guessPlatformTag() {
    const ua = navigator.userAgent || "";
    const os = /iPhone/i.test(ua)
      ? "iOS"
      : /iPad/i.test(ua)
      ? "iPadOS"
      : /Android/i.test(ua)
      ? "Android"
      : /Macintosh|Mac OS/i.test(ua)
      ? "macOS"
      : /Windows/i.test(ua)
      ? "Windows"
      : /Linux/i.test(ua)
      ? "Linux"
      : "Web";
    const br = /Edg\//i.test(ua)
      ? "Edge"
      : /Chrome\//i.test(ua)
      ? "Chrome"
      : /Firefox\//i.test(ua)
      ? "Firefox"
      : /Safari\//i.test(ua)
      ? "Safari"
      : "Browser";
    return `${os} · ${br}`;
  }

  function guessDeviceName() {
    const ua = navigator.userAgent || "";
    if (/iPhone/i.test(ua)) return "iPhone Safari";
    if (/iPad/i.test(ua)) return "iPad Safari";
    return guessPlatformTag().replace(" · ", " ");
  }

  function showToast(message) {
    const el = $("toast");
    el.textContent = message;
    el.classList.remove("hidden");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.classList.add("hidden"), 4500);
  }

  function errorMessage(code, retryAfterSec) {
    const d = t();
    switch (code) {
      case "invalid_code":
        return d.errInvalidCode;
      case "pairing_locked":
        return d.errPairingLocked.replace("{0}", String(retryAfterSec || 60));
      case "rate_limited":
        return d.errRateLimited;
      case "device_limit":
        return d.errDeviceLimit;
      case "pin_required":
        return d.errPinRequired;
      case "pin_invalid":
        return d.errPinInvalid;
      case "pin_locked":
        return d.errPinLocked;
      case "save_failed":
        return d.errSaveFailed;
      default:
        return `${d.errGeneric}${code || "unknown"}`;
    }
  }

  // One shared AudioContext: browsers allow only a few per page, and creating
  // one per beep leaks them when several approvals arrive together.
  let beepContext = null;
  function playBeep() {
    try {
      const Ctx = window.AudioContext || window.webkitAudioContext;
      if (!Ctx) return;
      if (!beepContext || beepContext.state === "closed") beepContext = new Ctx();
      const ctx = beepContext;
      if (ctx.state === "suspended") ctx.resume().catch(() => {});
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      osc.type = "sine";
      osc.frequency.value = 880;
      gain.gain.value = 0.08;
      osc.connect(gain);
      gain.connect(ctx.destination);
      osc.onended = () => {
        osc.disconnect();
        gain.disconnect();
      };
      osc.start();
      osc.stop(ctx.currentTime + 0.18);
    } catch (_) {}
  }

  function approvalTokenLabel(item) {
    return item.muse_name || item.token_note || item.token_hint || item.token_id;
  }

  function modeLabel(mode) {
    if (mode === "powershell") return "PowerShell";
    if (mode === "cmd") return "cmd";
    if (mode === "sh") return "sh";
    if (mode === "bash") return "Bash";
    if (mode === "zsh") return "Zsh";
    return t().modeDirect;
  }

  function notifyNewPending(item) {
    if (!alertsEnabled) return;
    playBeep();
    if ("Notification" in window && Notification.permission === "granted") {
      try {
        new Notification(t().notifyTitle, {
          body: item.requester ? t().desktopAction : `${approvalTokenLabel(item)}: ${item.command}`,
          tag: item.id,
        });
      } catch (_) {}
    }
  }

  async function apiPost(path, payload) {
    const resp = await fetch(path, {
      method: "POST",
      credentials: "same-origin",
      headers: {
        "Content-Type": "application/json",
        "X-MuseLink-CSRF": csrfToken,
      },
      body: JSON.stringify(payload || {}),
    });
    const data = await resp.json().catch(() => ({}));
    if (!resp.ok) {
      const err = new Error(data.error || `HTTP ${resp.status}`);
      err.code = data.error || `HTTP ${resp.status}`;
      err.status = resp.status;
      throw err;
    }
    return data;
  }

  function syncLangMenuUI() {
    document.documentElement.lang = lang;
    document.querySelectorAll("#lang-menu .lang-option").forEach((btn) => {
      const active = btn.dataset.lang === lang;
      btn.classList.toggle("active", active);
      btn.setAttribute("aria-checked", active ? "true" : "false");
    });
  }

  function applyStaticCopy() {
    const d = t();
    syncLangMenuUI();
    $("subtitle-text").textContent = d.subtitle;
    $("logout-btn").textContent = d.logout;
    $("notify-btn").textContent = alertsEnabled ? d.notifyOn : d.notifyOff;
    $("pair-title").textContent = d.pairTitle;
    $("pair-desc").textContent = d.pairDesc;
    $("pair-code-label").textContent = d.pairCodeLabel;
    $("pair-device-label").textContent = d.pairDeviceLabel;
    $("pair-submit-btn").textContent = d.pairSubmit;
    $("pair-security-note").textContent = d.pairNote;
    $("pending-sub").textContent = d.pendingSub;
    $("recent-title").textContent = d.recentTitle;
    $("recent-sub").textContent = d.recentSub;
    $("timed-title").textContent = d.timedTitle;
    $("timed-badge").textContent = d.timedBadge;
    $("timed-sub").textContent = d.timedSub;
    $("sessions-title").textContent = d.sessionsTitle;
    $("sessions-sub").textContent = d.sessionsSub;
    $("revoke-sessions-btn").textContent = d.sessionsRevokeAll;
    $("tokens-title").textContent = d.tokensTitle;
    $("tokens-sub").textContent = d.tokensSub;
    updateModalCopy();
  }

  function setConnBadge(status) {
    const d = t();
    const el = $("conn-badge");
    if (status === "offline") {
      el.classList.add("hidden");
      return;
    }
    el.classList.remove("hidden");
    el.className = "pill";
    if (status === "live") {
      el.classList.add("pill-ok");
      el.textContent = d.connLive;
    } else {
      el.classList.add("pill-warn");
      el.textContent = d.connRetry;
    }
  }

  function renderExposure(exposure) {
    const d = t();
    const el = $("exposure-badge");
    if (!exposure) {
      el.classList.add("hidden");
      return;
    }
    el.classList.remove("hidden");
    el.className = "pill pill-outline";
    if (exposure === "tailnet") {
      el.textContent = d.expTailnet;
    } else if (exposure === "public") {
      el.textContent = d.expPublic;
    } else {
      el.textContent = d.expLocal;
    }
  }

  function renderBanner() {
    const banner = $("timed-banner");
    const grants = (appState && appState.authenticated && appState.timed_grants) || [];
    if (grants.length === 0) {
      banner.classList.add("hidden");
      banner.textContent = "";
      return;
    }
    const d = t();
    const hasFull = grants.some((g) => g.tier === "full");
    const leadGrant = grants.find((g) => g.tier === "full") || grants[0];
    banner.className = `timed-banner ${hasFull ? "tier-full" : "tier-sandbox"}`;
    banner.textContent = "";

    const info = document.createElement("div");
    info.className = "timed-banner-info";
    const title = document.createElement("span");
    title.textContent = `⚠ ${hasFull ? d.bannerFull : d.bannerSandbox} · ${leadGrant.token_label}`;
    const timer = document.createElement("span");
    timer.className = "banner-timer";
    timer.dataset.expiresAt = String(leadGrant.expires_at_ms);
    timer.dataset.forceHours = "1";
    timer.textContent = formatDuration(leadGrant.expires_at_ms - Date.now(), true);
    info.append(title, timer);

    const killBtn = document.createElement("button");
    killBtn.type = "button";
    killBtn.className = "btn-banner-kill";
    killBtn.textContent = d.bannerKillBtn;
    killBtn.addEventListener("click", () => handleRevokeTimed(null));

    banner.append(info, killBtn);
  }

  function desktopActionCard(item) {
    const d = t();
    const card = document.createElement("article");
    card.className = "approval-card";

    const title = document.createElement("h3");
    title.className = "meta-label";
    title.textContent = d.desktopAction;
    const requester = document.createElement("div");
    requester.className = "meta-value";
    requester.textContent = `${item.requester} · ${item.token_hint}`;
    requester.dir = "auto";
    const target = document.createElement("div");
    target.className = "meta-value";
    target.textContent = `${item.window_title || item.application} · ${item.application} · ${item.process_id} / ${item.window_handle}`;
    target.dir = "auto";
    const expires = document.createElement("span");
    expires.className = "countdown-chip";
    const timer = document.createElement("span");
    timer.dataset.expiresAt = String(Date.now() + item.remaining_seconds * 1000);
    timer.dataset.prefix = d.expiresIn;
    timer.textContent = `${d.expiresIn} ${formatDuration(item.remaining_seconds * 1000, false)}`;
    expires.append(createClockIcon(), timer);
    card.append(title, requester, target, expires);

    const operation = {
      click: d.desktopClick,
      set_value: d.desktopSet,
      check: d.desktopCheck,
      uncheck: d.desktopUncheck,
    }[item.operation];
    const operationText = document.createElement("pre");
    operationText.className = "cmd-text";
    operationText.textContent = `${operation} · ${item.control || item.role}${item.value_preview == null ? "" : "\n" + item.value_preview}`;
    const box = document.createElement("div");
    box.className = "cmd-box";
    box.append(operationText);
    card.append(box);
    if (item.expected_text != null) {
      const expected = document.createElement("div");
      expected.className = "meta-value";
      expected.textContent = `${d.desktopExpected} · ${item.expected_text}`;
      expected.dir = "auto";
      card.append(expected);
    }

    const needsPin = Boolean(appState && appState.has_pin);
    let pinInput = null;
    if (needsPin) {
      const pinRow = document.createElement("div");
      pinRow.className = "approval-pin-row";
      pinInput = document.createElement("input");
      pinInput.type = "password";
      pinInput.className = "input";
      pinInput.placeholder = d.pinPlaceholder;
      pinInput.autocomplete = "off";
      pinRow.append(pinInput);
      card.append(pinRow);
    }

    const actions = document.createElement("div");
    actions.className = "approval-actions";
    for (const [decision, label, style] of [
      ["deny", d.btnDeny, "btn-outline"],
      ["allow_once", d.btnAllowOnce, "btn-primary"],
    ]) {
      const button = document.createElement("button");
      button.type = "button";
      button.className = `btn ${style}`;
      button.textContent = label;
      button.addEventListener("click", () =>
        handleDecide(item.id, decision, decision === "allow_once" && pinInput ? pinInput.value : null, card, true)
      );
      actions.append(button);
    }
    card.append(actions);
    return card;
  }

  function renderPending() {
    const d = t();
    const list = (appState && appState.pending_approvals) || [];
    const desktop = appState && appState.desktop_action;
    $("pending-title").textContent = `${d.pendingTitle}（${list.length + (desktop ? 1 : 0)}）`;

    const container = $("pending-list");
    container.textContent = "";
    if (desktop) container.append(desktopActionCard(desktop));
    if (!desktop && list.length === 0) {
      const empty = document.createElement("div");
      empty.className = "empty-state";
      empty.textContent = d.pendingEmpty;
      container.append(empty);
      return;
    }

    for (const item of list) {
      const card = document.createElement("article");
      card.className = "approval-card";

      // Top metadata row: Muse + Working Dir + Countdown
      const metaRow = document.createElement("div");
      metaRow.className = "approval-meta-row";

      const metaLeft = document.createElement("div");
      metaLeft.className = "approval-meta-left";

      const museCol = document.createElement("div");
      museCol.className = "meta-col";
      const museLbl = document.createElement("span");
      museLbl.className = "meta-label";
      museLbl.textContent = d.museLabel;
      const museVal = document.createElement("span");
      museVal.className = "meta-value";
      museVal.textContent = approvalTokenLabel(item);
      museCol.append(museLbl, museVal);

      const cwdCol = document.createElement("div");
      cwdCol.className = "meta-col";
      const cwdLbl = document.createElement("span");
      cwdLbl.className = "meta-label";
      cwdLbl.textContent = d.cwdLabel;
      const cwdVal = document.createElement("span");
      cwdVal.className = "meta-value";
      cwdVal.textContent = item.workspace_path;
      cwdCol.append(cwdLbl, cwdVal);

      metaLeft.append(museCol, cwdCol);

      const countdown = document.createElement("span");
      countdown.className = "countdown-chip";
      const countdownText = document.createElement("span");
      countdownText.dataset.expiresAt = String(item.expires_at_ms);
      countdownText.dataset.prefix = d.expiresIn;
      countdownText.textContent = `${d.expiresIn} ${formatDuration(item.expires_at_ms - Date.now(), false)}`;
      countdown.append(createClockIcon(), countdownText);

      metaRow.append(metaLeft, countdown);
      card.append(metaRow);

      // Command box + tags
      const cmdBlock = document.createElement("div");
      cmdBlock.className = "approval-cmd-block";

      const cmdGroup = document.createElement("div");
      cmdGroup.className = "approval-cmd-group";
      const cmdLbl = document.createElement("span");
      cmdLbl.className = "meta-label";
      cmdLbl.textContent = d.cmdLabel;

      const cmdBox = document.createElement("div");
      cmdBox.className = "cmd-box";
      const cmdText = document.createElement("pre");
      cmdText.className = "cmd-text";
      cmdText.textContent = item.command;

      const copyBtn = document.createElement("button");
      copyBtn.type = "button";
      copyBtn.className = "icon-btn";
      copyBtn.append(createCopyIcon());
      copyBtn.addEventListener("click", async () => {
        try {
          await navigator.clipboard.writeText(item.command);
          copyBtn.textContent = "";
          copyBtn.append(createCheckIcon());
          showToast(d.copiedCmd);
          setTimeout(() => {
            copyBtn.textContent = "";
            copyBtn.append(createCopyIcon());
          }, 1800);
        } catch (_) {
          showToast(d.copyFailed);
        }
      });

      cmdBox.append(cmdText, copyBtn);
      cmdGroup.append(cmdLbl, cmdBox);
      cmdBlock.append(cmdGroup);

      // Risk tags row
      const tagsRow = document.createElement("div");
      tagsRow.className = "approval-tags";

      const riskPill = document.createElement("span");
      riskPill.className = `pill ${
        item.tier === "always" ? "pill-risk-high" : item.tier === "session" ? "pill-risk-medium" : "pill-outline"
      }`;
      riskPill.textContent = item.tier === "always" ? d.riskAlways : item.tier === "session" ? d.riskSession : d.riskAuto;
      tagsRow.append(riskPill);

      const sandboxPill = document.createElement("span");
      sandboxPill.className = `pill ${item.sandboxed ? "pill-outline" : "pill-risk-high"}`;
      sandboxPill.textContent = item.sandboxed ? d.tagSandboxed : d.tagUnsandboxed;
      tagsRow.append(sandboxPill);

      const modePill = document.createElement("span");
      modePill.className = "pill pill-outline";
      modePill.textContent = modeLabel(item.mode);
      tagsRow.append(modePill);

      if (item.risk_tags && item.risk_tags.length > 0) {
        for (const tag of item.risk_tags) {
          const badge = document.createElement("span");
          badge.className = "pill pill-outline";
          badge.textContent = (d.tags && d.tags[tag]) || tag;
          tagsRow.append(badge);
        }
      }
      cmdBlock.append(tagsRow);
      card.append(cmdBlock);

      // Optional right-aligned PIN input
      const needsPin = Boolean(appState.has_pin && (item.tier === "always" || !item.sandboxed));
      let pinInput = null;
      if (needsPin) {
        const pinRow = document.createElement("div");
        pinRow.className = "approval-pin-row";
        pinInput = document.createElement("input");
        pinInput.type = "password";
        pinInput.className = "input";
        pinInput.placeholder = d.pinPlaceholder;
        pinInput.autocomplete = "off";
        pinRow.append(pinInput);
        card.append(pinRow);
      }

      // Right-aligned action footer
      const actions = document.createElement("div");
      actions.className = "approval-actions";

      const denyBtn = document.createElement("button");
      denyBtn.type = "button";
      denyBtn.className = "btn btn-outline";
      denyBtn.textContent = d.btnDeny;
      denyBtn.addEventListener("click", () => handleDecide(item.id, "deny", null, card));
      actions.append(denyBtn);

      if (item.allow_session) {
        const sessBtn = document.createElement("button");
        sessBtn.type = "button";
        sessBtn.className = "btn btn-outline";
        sessBtn.textContent = d.btnAllowSession;
        sessBtn.addEventListener("click", () =>
          handleDecide(item.id, "allow_session", pinInput ? pinInput.value : null, card)
        );
        actions.append(sessBtn);
      }

      const onceBtn = document.createElement("button");
      onceBtn.type = "button";
      onceBtn.className = "btn btn-primary";
      onceBtn.textContent = d.btnAllowOnce;
      onceBtn.addEventListener("click", () =>
        handleDecide(item.id, "allow_once", pinInput ? pinInput.value : null, card)
      );
      actions.append(onceBtn);

      card.append(actions);
      container.append(card);
    }
  }

  function renderTimedGrants() {
    const d = t();
    const list = (appState && appState.timed_grants) || [];
    const container = $("timed-list");
    container.textContent = "";

    const sw = $("timed-switch");
    const hasExecTokens = ((appState && appState.tokens) || []).some((tok) => tok.enabled && tok.effective_exec);
    const hasActive = list.length > 0;
    sw.setAttribute("aria-checked", hasActive ? "true" : "false");
    sw.disabled = !hasActive && (!appState || !appState.exec_enabled || !hasExecTokens);

    if (!hasActive) {
      return;
    }

    for (const g of list) {
      const row = document.createElement("div");
      row.className = "folder-row";

      const left = document.createElement("div");
      left.className = "folder-row-inline";

      const label = document.createElement("span");
      label.className = "folder-row-primary";
      label.textContent = g.token_label;

      const tierText = document.createElement("span");
      tierText.className = "folder-row-meta";
      tierText.textContent = g.tier === "full" ? d.tierFullShort : d.tierSandboxShort;

      const dot = document.createElement("span");
      dot.className = "folder-row-meta";
      dot.textContent = "·";

      const timer = document.createElement("span");
      timer.className = "folder-row-meta";
      timer.dataset.expiresAt = String(g.expires_at_ms);
      timer.dataset.forceHours = "1";
      timer.dataset.prefix = d.expiresIn;
      timer.textContent = `${d.expiresIn} ${formatDuration(g.expires_at_ms - Date.now(), true)}`;

      left.append(label, tierText, dot, timer);

      const revokeBtn = document.createElement("button");
      revokeBtn.type = "button";
      revokeBtn.className = "btn btn-ghost btn-sm";
      revokeBtn.textContent = d.btnRevoke;
      revokeBtn.addEventListener("click", () => handleRevokeTimed(g.token_id));

      row.append(left, revokeBtn);
      container.append(row);
    }
  }

  function renderSessions() {
    const d = t();
    const list = (appState && appState.sessions) || [];
    const btn = $("revoke-sessions-btn");
    btn.classList.toggle("hidden", list.length === 0);

    const container = $("sessions-list");
    const pager = $("sessions-pagination");
    container.textContent = "";
    if (pager) pager.textContent = "";
    if (list.length === 0) {
      if (pager) pager.classList.add("hidden");
      const empty = document.createElement("div");
      empty.className = "empty-state";
      empty.textContent = d.sessionsEmpty;
      container.append(empty);
      return;
    }

    const totalPages = Math.max(1, Math.ceil(list.length / SESSIONS_PAGE_SIZE));
    if (sessionsPage > totalPages) sessionsPage = totalPages;
    if (sessionsPage < 1) sessionsPage = 1;
    const start = (sessionsPage - 1) * SESSIONS_PAGE_SIZE;
    const pageItems = list.slice(start, start + SESSIONS_PAGE_SIZE);

    for (const s of pageItems) {
      const row = document.createElement("div");
      row.className = "folder-row";

      const left = document.createElement("div");
      left.className = "folder-row-left";

      const top = document.createElement("div");
      top.className = "folder-row-inline";
      const title = document.createElement("span");
      title.className = "folder-row-primary";
      title.textContent = s.token_label;
      if (s.expired) {
        const expBadge = document.createElement("span");
        expBadge.className = "pill pill-outline";
        expBadge.textContent = d.sessionExpired;
        top.append(title, expBadge);
      } else {
        const timer = document.createElement("span");
        timer.className = "folder-row-meta";
        timer.dataset.expiresAt = String(s.expires_at_ms);
        timer.dataset.forceHours = "1";
        timer.textContent = formatDuration(s.expires_at_ms - Date.now(), true);
        top.append(title, timer);
      }

      const path = document.createElement("div");
      path.className = "item-mono";
      path.textContent = s.workspace_path;

      left.append(top, path);

      const revokeBtn = document.createElement("button");
      revokeBtn.type = "button";
      revokeBtn.className = "btn btn-ghost btn-sm";
      revokeBtn.textContent = s.expired ? d.btnDismiss : d.btnRevoke;
      revokeBtn.addEventListener("click", () => handleRevokeSessions(s.token_id, s.workspace_path));

      row.append(left, revokeBtn);
      container.append(row);
    }

    if (pager) {
      if (totalPages <= 1) {
        pager.classList.add("hidden");
      } else {
        pager.classList.remove("hidden");
        const controls = document.createElement("div");
        controls.className = "pagination-controls";

        const prevBtn = document.createElement("button");
        prevBtn.type = "button";
        prevBtn.className = "page-btn";
        prevBtn.textContent = d.pagePrev;
        prevBtn.disabled = sessionsPage <= 1;
        prevBtn.addEventListener("click", () => {
          if (sessionsPage > 1) {
            sessionsPage -= 1;
            renderSessions();
          }
        });
        controls.append(prevBtn);

        for (let p = 1; p <= totalPages; p += 1) {
          const numBtn = document.createElement("button");
          numBtn.type = "button";
          numBtn.className = `page-btn${p === sessionsPage ? " is-active" : ""}`;
          numBtn.textContent = String(p);
          if (p === sessionsPage) {
            numBtn.setAttribute("aria-current", "page");
          }
          numBtn.addEventListener("click", () => {
            if (sessionsPage !== p) {
              sessionsPage = p;
              renderSessions();
            }
          });
          controls.append(numBtn);
        }

        const nextBtn = document.createElement("button");
        nextBtn.type = "button";
        nextBtn.className = "page-btn";
        nextBtn.textContent = d.pageNext;
        nextBtn.disabled = sessionsPage >= totalPages;
        nextBtn.addEventListener("click", () => {
          if (sessionsPage < totalPages) {
            sessionsPage += 1;
            renderSessions();
          }
        });
        controls.append(nextBtn);

        const summary = document.createElement("span");
        summary.className = "pagination-summary";
        summary.textContent = d.pageSummary
          .replace("{0}", String(sessionsPage))
          .replace("{1}", String(totalPages))
          .replace("{2}", String(list.length));

        pager.append(controls, summary);
      }
    }
  }

  function renderTokens() {
    const d = t();
    const list = (appState && appState.tokens) || [];
    const container = $("tokens-list");
    container.textContent = "";
    if (list.length === 0) {
      const empty = document.createElement("div");
      empty.className = "empty-state";
      empty.textContent = d.tokensEmpty;
      container.append(empty);
      return;
    }

    for (const tok of list) {
      const row = document.createElement("div");
      row.className = "folder-row";

      const left = document.createElement("div");
      left.className = "folder-row-inline";
      const title = document.createElement("span");
      title.className = "folder-row-primary";
      title.textContent = tok.display_name;
      const hint = document.createElement("span");
      hint.className = "folder-row-meta";
      hint.textContent = tok.token_hint;
      left.append(title, hint);

      row.append(left);

      if (tok.enabled) {
        const disBtn = document.createElement("button");
        disBtn.type = "button";
        disBtn.className = "btn btn-ghost-danger btn-sm";
        disBtn.textContent = d.btnDisableToken;
        disBtn.addEventListener("click", () => handleDisableToken(tok.id));
        row.append(disBtn);
      } else {
        const disabledLbl = document.createElement("span");
        disabledLbl.className = "status-text-muted";
        disabledLbl.textContent = d.tokenDisabled;
        row.append(disabledLbl);
      }

      container.append(row);
    }
  }

  function renderRecent() {
    const d = t();
    const list = (appState && appState.recent_execs) || [];
    const container = $("recent-list");
    const pager = $("recent-pagination");
    container.textContent = "";
    if (pager) pager.textContent = "";
    if (list.length === 0) {
      if (pager) pager.classList.add("hidden");
      const empty = document.createElement("div");
      empty.className = "empty-state";
      empty.textContent = d.recentEmpty;
      container.append(empty);
      return;
    }

    const totalPages = Math.max(1, Math.ceil(list.length / RECENT_PAGE_SIZE));
    if (recentPage > totalPages) recentPage = totalPages;
    if (recentPage < 1) recentPage = 1;
    const start = (recentPage - 1) * RECENT_PAGE_SIZE;
    const pageItems = list.slice(start, start + RECENT_PAGE_SIZE);

    for (const item of pageItems) {
      const row = document.createElement("div");
      row.className = "recent-row";

      const head = document.createElement("div");
      head.className = "recent-head";
      const title = document.createElement("span");
      title.className = "item-title";
      title.textContent = item.token_label;

      const pill = document.createElement("span");
      const nonzeroExit =
        item.status === "completed" && item.exit_code != null && item.exit_code !== 0;
      const ok = item.status === "completed" && !nonzeroExit;
      const bad =
        nonzeroExit ||
        item.status === "failed" ||
        item.status === "denied" ||
        item.status === "timed_out" ||
        item.status === "expired";
      pill.className = `pill ${ok ? "pill-ok" : bad ? "pill-danger" : "pill-warn"}`;
      const stKey = nonzeroExit ? "exited_nonzero" : item.status;
      const stText = (d.statuses && d.statuses[stKey]) || item.status;
      pill.textContent = item.exit_code != null ? `${stText} (${item.exit_code})` : stText;
      head.append(title, pill);

      const cmd = document.createElement("div");
      cmd.className = "item-mono";
      cmd.textContent = item.command;

      const meta = document.createElement("div");
      meta.className = "meta-line";
      const parts = [item.workspace_path];
      if (item.actor) parts.push(item.actor);
      meta.textContent = parts.join(" · ");

      row.append(head, cmd, meta);
      container.append(row);
    }

    if (pager) {
      if (totalPages <= 1) {
        pager.classList.add("hidden");
      } else {
        pager.classList.remove("hidden");
        const controls = document.createElement("div");
        controls.className = "pagination-controls";

        const prevBtn = document.createElement("button");
        prevBtn.type = "button";
        prevBtn.className = "page-btn";
        prevBtn.textContent = d.pagePrev;
        prevBtn.disabled = recentPage <= 1;
        prevBtn.addEventListener("click", () => {
          if (recentPage > 1) {
            recentPage -= 1;
            renderRecent();
          }
        });
        controls.append(prevBtn);

        for (let p = 1; p <= totalPages; p += 1) {
          const numBtn = document.createElement("button");
          numBtn.type = "button";
          numBtn.className = `page-btn${p === recentPage ? " is-active" : ""}`;
          numBtn.textContent = String(p);
          if (p === recentPage) {
            numBtn.setAttribute("aria-current", "page");
          }
          numBtn.addEventListener("click", () => {
            if (recentPage !== p) {
              recentPage = p;
              renderRecent();
            }
          });
          controls.append(numBtn);
        }

        const nextBtn = document.createElement("button");
        nextBtn.type = "button";
        nextBtn.className = "page-btn";
        nextBtn.textContent = d.pageNext;
        nextBtn.disabled = recentPage >= totalPages;
        nextBtn.addEventListener("click", () => {
          if (recentPage < totalPages) {
            recentPage += 1;
            renderRecent();
          }
        });
        controls.append(nextBtn);

        const summary = document.createElement("span");
        summary.className = "pagination-summary";
        summary.textContent = d.pageSummary
          .replace("{0}", String(recentPage))
          .replace("{1}", String(totalPages))
          .replace("{2}", String(list.length));

        pager.append(controls, summary);
      }
    }
  }

  function applyState(next) {
    if (!next) return;
    appState = next;

    if (!next.authenticated) {
      csrfToken = "";
      currentSeq = 0;
      recentPage = 1;
      sessionsPage = 1;
      knownPendingIds.clear();
      stopPolling();
      closeTimedModal();
      setConnBadge("offline");
      $("host-label").textContent = "";
      $("host-label").classList.add("hidden");
      renderExposure(null);
      $("pair-view").classList.remove("hidden");
      $("console-view").classList.add("hidden");
      $("device-rename-btn").classList.add("hidden");
      $("logout-btn").classList.add("hidden");
      $("notify-btn").classList.add("hidden");
      $("timed-banner").classList.add("hidden");
      return;
    }

    $("host-label").textContent = `${t().hostPrefix}${next.host_name || "MuseLink"}`;
    $("host-label").classList.remove("hidden");
    renderExposure(next.exposure);

    csrfToken = next.csrf_token || "";
    if (typeof next.seq === "number") {
      currentSeq = next.seq;
    }

    const nextPending = [...(next.pending_approvals || [])];
    if (next.desktop_action) nextPending.push(next.desktop_action);
    for (const item of nextPending) {
      if (!knownPendingIds.has(item.id)) {
        notifyNewPending(item);
      }
    }
    knownPendingIds = new Set(nextPending.map((i) => i.id));

    $("pair-view").classList.add("hidden");
    $("console-view").classList.remove("hidden");
    $("device-rename-btn").textContent = `${t().controllerPrefix}${(next.device && next.device.label) || guessDeviceName()}`;
    $("device-rename-btn").classList.remove("hidden");
    $("logout-btn").classList.remove("hidden");
    $("notify-btn").classList.remove("hidden");

    renderBanner();
    renderPending();
    renderTimedGrants();
    renderSessions();
    renderTokens();
    renderRecent();
  }

  async function handleDecide(id, decision, pin, cardEl, desktop = false) {
    const buttons = cardEl.querySelectorAll("button");
    buttons.forEach((b) => (b.disabled = true));
    try {
      const collection = desktop ? "desktop-actions" : "approvals";
      const res = await apiPost(`/approval/api/${collection}/${encodeURIComponent(id)}/decide`, {
        decision,
        pin: pin || undefined,
      });
      if (res.state) applyState(res.state);
      showToast(t().toastApproved);
    } catch (err) {
      buttons.forEach((b) => (b.disabled = false));
      showToast(errorMessage(err.code));
    }
  }

  async function handleRevokeTimed(tokenId) {
    try {
      const res = await apiPost("/approval/api/timed-grants/revoke", {
        token_id: tokenId,
        abort_running: true,
      });
      if (res.state) applyState(res.state);
      showToast(t().toastTimedOff);
    } catch (err) {
      showToast(errorMessage(err.code));
    }
  }

  async function handleRevokeSessions(tokenId, workspacePath) {
    try {
      const payload = tokenId && workspacePath ? { token_id: tokenId, workspace_path: workspacePath } : {};
      const res = await apiPost("/approval/api/sessions/revoke", payload);
      if (res.state) applyState(res.state);
      showToast(t().toastSessionsOff);
    } catch (err) {
      showToast(errorMessage(err.code));
    }
  }

  async function handleDisableToken(tokenId) {
    try {
      const res = await apiPost(`/approval/api/tokens/${encodeURIComponent(tokenId)}/disable`, {});
      if (res.state) applyState(res.state);
      showToast(t().toastTokenDisabled);
    } catch (err) {
      showToast(errorMessage(err.code));
    }
  }

  // ---- Timed Grant Modal (matches MuseLink desktop TimedGrantDialog) ----
  function getSelectedDurationSec() {
    if (modalPreset === "custom") {
      const h = Math.max(1, Math.min(24, parseInt($("tm-hours-input").value || "1", 10) || 1));
      return h * 3600;
    }
    return parseInt(modalPreset, 10) || 1800;
  }

  function renderAckLabel(isFull) {
    const d = t();
    const el = $("tm-ack-label");
    el.textContent = "";
    const cb = $("tm-ack-checkbox");
    cb.classList.toggle("tier-full", isFull);

    if (!isFull) {
      el.textContent = d.tmAckSandbox;
      return;
    }

    const parts = d.tmAckFull.split("{0}");
    if (parts[0]) el.append(document.createTextNode(parts[0]));

    const anchor = document.createElement("span");
    anchor.className = "tooltip-anchor";
    anchor.tabIndex = 0;
    anchor.textContent = d.tmDisclaimerLink;
    anchor.addEventListener("click", (e) => {
      e.preventDefault();
      e.stopPropagation();
      anchor.classList.toggle("is-open");
    });

    const bubble = document.createElement("span");
    bubble.className = "tooltip-bubble";
    bubble.setAttribute("role", "tooltip");
    bubble.textContent = d.tmDisclaimer;
    anchor.append(bubble);

    el.append(anchor);
    if (parts[1]) el.append(document.createTextNode(parts[1]));
  }

  function updateModalCopy() {
    const d = t();
    const isFull = modalTier === "full";
    $("tm-title").textContent = isFull ? d.tmTitleFull : d.tmTitleSandbox;
    $("tm-lead").textContent = isFull ? d.tmLeadFull : d.tmLeadSandbox;
    $("tm-token-label").textContent = d.tmTokenLabel;
    $("tm-tier-label").textContent = d.tmTierLabel;
    $("tm-tier-sandbox").textContent = d.tmTierSandbox;
    $("tm-tier-full").textContent = d.tmTierFull;
    $("tm-duration-label").textContent = d.tmDurationLabel;
    $("tm-preset-900").textContent = d.tmPreset15;
    $("tm-preset-1800").textContent = d.tmPreset30;
    $("tm-preset-3600").textContent = d.tmPreset60;
    $("tm-custom-btn").textContent = d.tmCustomBtn;
    $("tm-hours-unit").textContent = d.tmHoursUnit;
    $("tm-cap1-title").textContent = isFull ? d.tmCap1TitleFull : d.tmCap1TitleSandbox;
    $("tm-cap1-desc").textContent = isFull ? d.tmCap1DescFull : d.tmCap1DescSandbox;
    $("tm-cap2-title").textContent = isFull ? d.tmCap2TitleFull : d.tmCap2TitleSandbox;
    $("tm-cap2-desc").textContent = isFull ? d.tmCap2DescFull : d.tmCap2DescSandbox;
    $("tm-cap3-title").textContent = isFull ? d.tmCap3TitleFull : d.tmCap3TitleSandbox;
    $("tm-cap3-desc").textContent = isFull ? d.tmCap3DescFull : d.tmCap3DescSandbox;
    $("tm-pin-label").textContent = d.tmPinLabel;
    $("tm-cancel-btn").textContent = d.tmCancel;

    const warnSvg = $("tm-warn-svg");
    warnSvg.classList.toggle("warn-red", isFull);
    warnSvg.classList.toggle("warn-amber", !isFull);

    const cap1Ico = $("tm-cap1-ico");
    cap1Ico.className = `risk-ico ${isFull ? "risk-ico-red" : "risk-ico-blue"}`;
    cap1Ico.textContent = "";
    cap1Ico.append(createShieldIcon(isFull));

    $("tm-tier-sandbox").className = `seg-btn ${!isFull ? "active" : ""}`;
    $("tm-tier-full").className = `seg-btn ${isFull ? "active" : ""}`;

    $("tm-custom-wrap").classList.toggle("hidden", modalPreset !== "custom");
    const durHours = Math.round(getSelectedDurationSec() / 3600);
    const needsLongConfirm = isFull && getSelectedDurationSec() > 4 * 3600;
    $("tm-long-confirm-field").classList.toggle("hidden", !needsLongConfirm);
    if (needsLongConfirm) {
      $("tm-long-confirm-label").textContent = d.tmLongConfirmLabel.replace("{0}", String(durHours));
      $("tm-long-confirm-input").placeholder = d.tmLongConfirmPlaceholder.replace("{0}", String(durHours));
    }
    $("tm-pin-field").classList.toggle("hidden", !(isFull && appState && appState.has_pin));

    document.querySelectorAll("#tm-preset-row .preset-btn").forEach((btn) => {
      btn.classList.toggle("active", btn.dataset.sec === modalPreset);
    });

    renderAckLabel(isFull);
    updateModalConfirmState();
  }

  function startModalCountdownIfNeeded() {
    clearInterval(modalCountdownTimer);
    const durSec = getSelectedDurationSec();
    modalCountdownLeft = modalTier === "full" ? 5 : durSec > 3600 ? 3 : 0;
    updateModalConfirmState();
    if (modalCountdownLeft > 0) {
      modalCountdownTimer = setInterval(() => {
        modalCountdownLeft = Math.max(0, modalCountdownLeft - 1);
        updateModalConfirmState();
        if (modalCountdownLeft <= 0) clearInterval(modalCountdownTimer);
      }, 1000);
    }
  }

  function updateModalConfirmState() {
    const d = t();
    const isFull = modalTier === "full";
    const ack = $("tm-ack-checkbox").checked;
    const tokId = $("tm-token-select").value;
    const durSec = getSelectedDurationSec();
    const needsLongConfirm = isFull && durSec > 4 * 3600;
    const expectedHours = String(Math.round(durSec / 3600));
    const longConfirmOk = !needsLongConfirm || $("tm-long-confirm-input").value.trim() === expectedHours;
    const needsPin = Boolean(isFull && appState && appState.has_pin);
    const pinOk = !needsPin || $("tm-pin-input").value.trim().length > 0;
    const btn = $("tm-confirm-btn");
    btn.className = `btn ${isFull ? "btn-danger-confirm" : "btn-warn-confirm"}`;
    btn.disabled = !ack || !tokId || !longConfirmOk || !pinOk || modalCountdownLeft > 0;
    btn.textContent = "";
    btn.append(
      createWarnIcon(),
      document.createTextNode(
        modalCountdownLeft > 0
          ? d.tmConfirmCountdown.replace("{0}", String(modalCountdownLeft))
          : d.tmConfirm
      )
    );
  }

  function openTimedModal() {
    const tokens = ((appState && appState.tokens) || []).filter((tok) => tok.enabled && tok.effective_exec);
    const select = $("tm-token-select");
    select.textContent = "";
    if (tokens.length === 0) {
      showToast(t().tmNoExecToken);
      return;
    }
    for (const tok of tokens) {
      const opt = document.createElement("option");
      opt.value = tok.id;
      opt.textContent = `${tok.display_name} (${tok.token_hint})`;
      select.append(opt);
    }
    modalTier = "sandbox";
    modalPreset = "1800";
    $("tm-hours-input").value = "2";
    $("tm-long-confirm-input").value = "";
    $("tm-ack-checkbox").checked = false;
    $("tm-pin-input").value = "";
    $("tm-error").classList.add("hidden");
    $("timed-modal-backdrop").classList.remove("hidden");
    updateModalCopy();
    startModalCountdownIfNeeded();
  }

  function closeTimedModal() {
    clearInterval(modalCountdownTimer);
    $("timed-modal-backdrop").classList.add("hidden");
  }

  async function submitTimedModal() {
    const tokenId = $("tm-token-select").value;
    const durationSec = getSelectedDurationSec();
    const pin = $("tm-pin-input").value.trim();
    const errEl = $("tm-error");
    errEl.classList.add("hidden");
    $("tm-confirm-btn").disabled = true;
    try {
      const res = await apiPost("/approval/api/timed-grants", {
        token_id: tokenId,
        tier: modalTier,
        duration_sec: durationSec,
        confirmed: true,
        pin: pin || undefined,
      });
      closeTimedModal();
      if (res.state) applyState(res.state);
      showToast(t().toastTimedOn);
    } catch (err) {
      errEl.textContent = errorMessage(err.code);
      errEl.classList.remove("hidden");
      updateModalConfirmState();
    }
  }

  // ---- Long-polling loop ----
  // Each start gets its own generation number. A loop that was stopped while
  // it was waiting (request or back-off) sees a newer generation when it wakes
  // up and exits, so stop + start can never leave two loops polling at once.
  let pollGeneration = 0;

  function stopPolling() {
    pollRunning = false;
    pollGeneration += 1;
    if (pollController) {
      pollController.abort();
      pollController = null;
    }
  }

  async function startPolling() {
    if (pollRunning) return;
    pollRunning = true;
    pollGeneration += 1;
    const generation = pollGeneration;
    const active = () => pollRunning && generation === pollGeneration;
    let backoff = 1000;
    while (active()) {
      const controller = new AbortController();
      pollController = controller;
      try {
        const resp = await fetch(`/approval/api/poll?since=${currentSeq}&wait_ms=20000`, {
          method: "GET",
          credentials: "same-origin",
          signal: controller.signal,
        });
        if (!active()) return;
        if (resp.status === 401 || resp.status === 404) {
          stopPolling();
          applyState({ authenticated: false });
          showToast(t().toastRevoked);
          return;
        }
        if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
        const data = await resp.json();
        if (!active()) return;
        backoff = 1000;
        setConnBadge("live");
        applyState(data);
      } catch (err) {
        if (!active() || (err && err.name === "AbortError")) return;
        setConnBadge("retry");
        await new Promise((r) => setTimeout(r, backoff));
        backoff = Math.min(backoff * 2, 10000);
      }
    }
  }

  let bootstrapPrepared = false;
  let bootstrapBackoff = 3000;
  function scheduleBootstrapRetry() {
    setConnBadge("retry");
    const delay = bootstrapBackoff;
    bootstrapBackoff = Math.min(bootstrapBackoff * 2, 10000);
    setTimeout(bootstrap, delay);
  }
  async function bootstrap() {
    if (appState && appState.authenticated) return;
    if (!bootstrapPrepared) {
      // Only once: a retry must not overwrite what the user typed meanwhile.
      bootstrapPrepared = true;
      $("pair-device-input").value = guessDeviceName();
      applyStaticCopy();
    }
    let resp;
    try {
      resp = await fetch("/approval/api/state", { credentials: "same-origin" });
    } catch (_) {
      // The first request failed (for example the tunnel was still coming
      // up). Try again instead of leaving the page stuck until a reload.
      if (!(appState && appState.authenticated)) scheduleBootstrapRetry();
      return;
    }
    if (appState && appState.authenticated) return;
    try {
      if (resp.status === 502 || resp.status === 503 || resp.status === 504) {
        scheduleBootstrapRetry();
        return;
      }
      if (!resp.ok) {
        setConnBadge("offline");
        return;
      }
      const data = await resp.json();
      if (appState && appState.authenticated) return;
      bootstrapBackoff = 3000;
      applyState(data);
      if (data.authenticated) {
        setConnBadge("live");
        startPolling();
      }
    } catch (_) {
      if (!(appState && appState.authenticated)) scheduleBootstrapRetry();
    }
  }

  // ---- Live 1-second countdown ticker ----
  setInterval(() => {
    const now = Date.now();
    document.querySelectorAll("[data-expires-at]").forEach((el) => {
      const target = Number(el.dataset.expiresAt || "0");
      if (!target) return;
      const forceHours = el.dataset.forceHours === "1";
      const formatted = formatDuration(target - now, forceHours);
      const prefix = el.dataset.prefix;
      el.textContent = prefix ? `${prefix} ${formatted}` : formatted;
    });
  }, 1000);

  // ---- Language popover menu ----
  function closeLangMenu() {
    $("lang-menu").classList.add("hidden");
    $("lang-toggle-btn").setAttribute("aria-expanded", "false");
  }

  $("lang-toggle-btn").addEventListener("click", (e) => {
    e.stopPropagation();
    const menu = $("lang-menu");
    const open = menu.classList.toggle("hidden");
    $("lang-toggle-btn").setAttribute("aria-expanded", open ? "false" : "true");
  });

  $("lang-menu").addEventListener("click", (e) => {
    const btn = e.target.closest("[data-lang]");
    if (!btn) return;
    lang = btn.dataset.lang;
    localStorage.setItem("ml_approval_lang", lang);
    closeLangMenu();
    applyStaticCopy();
    if (appState) applyState(appState);
    if (!$("timed-modal-backdrop").classList.contains("hidden")) {
      updateModalCopy();
    }
  });

  document.addEventListener("keydown", (e) => {
    if (e.key !== "Escape") return;
    closeLangMenu();
    if (!$("timed-modal-backdrop").classList.contains("hidden")) {
      closeTimedModal();
    }
  });

  document.addEventListener("click", (e) => {
    if (!$("lang-menu-wrap").contains(e.target)) {
      closeLangMenu();
    }
    document.querySelectorAll(".tooltip-anchor.is-open").forEach((el) => {
      if (!el.contains(e.target)) el.classList.remove("is-open");
    });
  });

  // ---- Event Listeners ----
  $("notify-btn").addEventListener("click", async () => {
    alertsEnabled = !alertsEnabled;
    localStorage.setItem("ml_approval_alerts", alertsEnabled ? "1" : "0");
    if (alertsEnabled && "Notification" in window && Notification.permission === "default") {
      try {
        await Notification.requestPermission();
      } catch (_) {}
    }
    applyStaticCopy();
  });

  $("device-rename-btn").addEventListener("click", async () => {
    const current = (appState && appState.device && appState.device.label) || "";
    const next = window.prompt(t().renamePrompt, current);
    if (next == null) return;
    const trimmed = next.trim();
    if (!trimmed || trimmed === current) return;
    try {
      const res = await apiPost("/approval/api/device-name", { label: trimmed });
      if (res.state) applyState(res.state);
      showToast(t().renameSaved);
    } catch (err) {
      showToast(errorMessage(err.code));
    }
  });

  let logoutInFlight = false;
  $("logout-btn").addEventListener("click", async () => {
    if (logoutInFlight) return;
    logoutInFlight = true;
    const btn = $("logout-btn");
    btn.disabled = true;
    stopPolling();
    try {
      await apiPost("/approval/api/logout", {});
    } catch (err) {
      // 401/404 mean the session is already gone. Anything else means the
      // sign-out did not happen: say so and keep the session visible.
      if (!err || (err.status !== 401 && err.status !== 404)) {
        showToast(errorMessage(err && err.code));
        startPolling();
        return;
      }
    } finally {
      logoutInFlight = false;
      btn.disabled = false;
    }
    applyState({ authenticated: false });
  });

  $("pair-code-input").addEventListener("input", (e) => {
    const raw = e.target.value.toUpperCase().replace(/[^A-Z0-9]/g, "").slice(0, 12);
    const grouped = raw.match(/.{1,4}/g);
    e.target.value = grouped ? grouped.join("-") : raw;
  });

  $("pair-form").addEventListener("submit", async (e) => {
    e.preventDefault();
    const errEl = $("pair-error");
    errEl.classList.add("hidden");
    $("pair-submit-btn").disabled = true;
    try {
      const resp = await fetch("/approval/api/pair", {
        method: "POST",
        credentials: "same-origin",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          code: $("pair-code-input").value.trim(),
          label: $("pair-device-input").value.trim() || undefined,
          platform: guessPlatformTag(),
        }),
      });
      const data = await resp.json().catch(() => ({}));
      if (!resp.ok) {
        errEl.textContent = errorMessage(data.error, data.retry_after_sec);
        errEl.classList.remove("hidden");
        return;
      }
      $("pair-code-input").value = "";
      applyState(data);
      setConnBadge("live");
      startPolling();
    } catch (_) {
      errEl.textContent = errorMessage("network");
      errEl.classList.remove("hidden");
    } finally {
      $("pair-submit-btn").disabled = false;
    }
  });

  $("timed-switch").addEventListener("click", () => {
    const list = (appState && appState.timed_grants) || [];
    if (list.length > 0) {
      void handleRevokeTimed(null);
    } else {
      openTimedModal();
    }
  });

  $("revoke-sessions-btn").addEventListener("click", () => void handleRevokeSessions(null, null));
  $("tm-close-btn").addEventListener("click", closeTimedModal);
  $("tm-cancel-btn").addEventListener("click", closeTimedModal);
  $("tm-confirm-btn").addEventListener("click", submitTimedModal);
  $("timed-modal-backdrop").addEventListener("click", (e) => {
    if (e.target === $("timed-modal-backdrop")) closeTimedModal();
  });

  $("tm-tier-group").addEventListener("click", (e) => {
    const btn = e.target.closest("[data-tier]");
    if (!btn || btn.dataset.tier === modalTier) return;
    modalTier = btn.dataset.tier;
    $("tm-ack-checkbox").checked = false;
    updateModalCopy();
    startModalCountdownIfNeeded();
  });

  $("tm-preset-row").addEventListener("click", (e) => {
    const btn = e.target.closest("[data-sec]");
    if (!btn || btn.dataset.sec === modalPreset) return;
    modalPreset = btn.dataset.sec;
    updateModalCopy();
    startModalCountdownIfNeeded();
  });

  $("tm-hours-input").addEventListener("input", () => {
    $("tm-long-confirm-input").value = "";
    updateModalCopy();
    startModalCountdownIfNeeded();
  });
  $("tm-long-confirm-input").addEventListener("input", updateModalConfirmState);
  $("tm-ack-checkbox").addEventListener("change", updateModalConfirmState);
  $("tm-pin-input").addEventListener("input", updateModalConfirmState);
  $("tm-token-select").addEventListener("change", updateModalConfirmState);

  bootstrap();
})();
