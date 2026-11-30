import type { AgentTokenView, FileAccessMode, FileAccessPolicy, FolderGrant } from "@/lib/use-bridge";
import type { Language, Translate } from "@/lib/i18n";

export interface ConnectorCapabilities {
  search: boolean;
  read: boolean;
  write: boolean;
  exec: boolean;
}

export function formatTokenLabel(token: Pick<AgentTokenView, "muse_name" | "note" | "token_hint">) {
  const name = token.muse_name?.trim();
  const note = token.note.trim();
  if (name && note) return `${name} (${note})`;
  if (name) return name;
  if (note) return note;
  return token.token_hint;
}

export function tokenCapabilities(token: AgentTokenView): ConnectorCapabilities {
  return {
    search: token.effective_search,
    read: token.effective_read,
    write: token.effective_write,
    exec: token.effective_exec,
  };
}

export const accessOperations = ["search", "read", "write"] as const;

export function folderGrantEnabled(policy: FileAccessPolicy, operation: keyof FolderGrant, alias: string) {
  return policy.folder_grants?.[alias]?.[operation] ?? true;
}

export function editFileAccessPolicy(
  saved: FileAccessPolicy | null,
  mode: FileAccessMode,
  roots: FileAccessPolicy["roots"],
  disks: string[] | null,
): FileAccessPolicy {
  const scope = mode === "full" ? "all_local" : "folders";
  const savedAliases = Object.keys(saved?.roots ?? {});
  const hasRestrictedFolders = (operation: keyof FolderGrant) => !!saved
    && saved[operation] === "folders"
    && savedAliases.some(alias => !folderGrantEnabled(saved, operation, alias));
  const operationScope = (operation: keyof FolderGrant) => {
    if (!saved) return scope;
    if (saved.mode === mode || saved[operation] === "off") return saved[operation];
    return mode === "full" && hasRestrictedFolders(operation) ? "folders" : scope;
  };
  const search = operationScope("search");
  const read = operationScope("read");
  const write = operationScope("write");
  const scopes = [search, read, write];
  const policy: FileAccessPolicy = {
    mode,
    roots: mode === "folders" || scopes.includes("folders") ? roots : saved?.mode === mode ? saved.roots : {},
    disks: scopes.includes("all_local") ? disks ?? undefined : undefined,
    search,
    read,
    write,
  };
  if (saved?.folder_grants && (saved.mode === mode || scopes.includes("folders"))) {
    const aliasByPath = new Map(savedAliases.map(alias => [saved.roots[alias], alias]));
    const grantsForRoot = (alias: string | undefined, operation: keyof FolderGrant) => {
      if (alias !== undefined && (saved.mode === mode || saved[operation] === "folders")) {
        return folderGrantEnabled(saved, operation, alias);
      }
      if (saved[operation] !== "folders") return true;
      // New folders follow the operation's current policy.
      return savedAliases.some(previous => folderGrantEnabled(saved, operation, previous));
    };
    policy.folder_grants = Object.fromEntries(Object.entries(policy.roots).map(([alias, path]) => {
      const previous = saved.roots[alias] === path ? alias : aliasByPath.get(path);
      return [alias, {
        search: grantsForRoot(previous, "search"),
        read: grantsForRoot(previous, "read"),
        write: grantsForRoot(previous, "write"),
      }];
    }));
  }
  return policy;
}

export function hasFileGrant(policy: FileAccessPolicy | null) {
  return !!policy && accessOperations.some(operation => policy[operation] === "all_local"
    || (policy[operation] === "folders" && Object.keys(policy.roots).some(alias => folderGrantEnabled(policy, operation, alias))));
}

export function accessPolicyKey(policy: FileAccessPolicy) {
  // Snapshot events and IPC replies can serialize object fields in different orders.
  const roots = Object.keys(policy.roots).sort().map(alias => [alias, policy.roots[alias]]);
  const grants = policy.folder_grants;
  const folderGrants = grants ? Object.keys(grants).sort().map(alias => {
    const { search, read, write } = grants[alias];
    return [alias, search, read, write];
  }) : null;
  const fields = [policy.mode, policy.search, policy.read, policy.write, roots, folderGrants];
  return JSON.stringify(policy.disks ? [...fields, [...policy.disks].sort()] : fields);
}

export const agentCredentialIssue = (t: Translate) => ({
  title: t("生成 Muse 专用令牌？"),
  description: t("连接开启时，持有此令牌的 Muse 可以按已保存的搜索、读取与写入权限访问本机文件。令牌应填入 Muse 安全卡片。"),
  action: t("生成专用令牌"),
  busy: t("正在生成 Muse 专用令牌"),
  done: t("Muse 专用令牌已生成"),
});

export function agentTrial(
  t: Translate,
  policy: FileAccessPolicy | null,
  preferredAlias?: string | null,
  token?: AgentTokenView | null,
) {
  const tokenAllowedRoots = token?.roots ? new Set(token.roots) : null;
  const allowsOp = (key: "read" | "search") => {
    if (token && !token.scopes[key]) return false;
    if (!policy) return false;
    if (policy[key] === "all_local") {
      if (!tokenAllowedRoots) return true;
      return (token?.effective_roots.length ?? 0) > 0;
    }
    return policy[key] === "folders"
      && Object.keys(policy.roots).some(alias =>
        folderGrantEnabled(policy, key, alias) && (!tokenAllowedRoots || tokenAllowedRoots.has(alias)),
      );
  };
  const operation = (["read", "search"] as const).find(allowsOp);
  const aliases = policy && operation && policy[operation] === "folders"
    ? Object.keys(policy.roots)
      .filter(alias => folderGrantEnabled(policy, operation, alias) && (!tokenAllowedRoots || tokenAllowedRoots.has(alias)))
      .sort()
    : [];
  const alias = preferredAlias && aliases.includes(preferredAlias) ? preferredAlias : aliases[0] ?? "";
  const folder = alias ? t("目录 {0}", JSON.stringify(alias)) : t("已授权的磁盘");

  if (operation === "read") return {
    aliases, alias, operation,
    prepare: alias ? t("请在目录「{0}」准备一份无敏感内容的 hello.txt。", alias) : t("请准备一份已授权、可以安全试读的文件。"),
    instruction: alias
      ? t("在 {0} 读取 hello.txt。若样本尚未准备，请先问我试读文件路径。", folder)
      : t("先问我要试读的文件路径，再在该路径所对应的授权目录内读取文件。"),
    confirm: t("我已在 Muse 读到文件"),
  };
  if (operation === "search") return {
    aliases, alias, operation,
    prepare: alias ? t("请选一个目录「{0}」里已知的文件名。", alias) : t("请选一个已授权磁盘里已知的文件名。"),
    instruction: t("先问我要找的文件名，再在{0}中搜索，返回实际匹配的路径。若索引仍在建立，请等候并重试。", folder),
    confirm: t("我已在 Muse 找到文件"),
  };
  return {
    aliases, alias, operation,
    prepare: t("你可以在 Muse 核对已授权的目录和权限。"),
    instruction: t("调用 GET /agent/v1/roots，告诉我各操作已授权的目录。确认授权即可，无需创建文件。"),
    confirm: t("我已在 Muse 核对授权"),
  };
}

export function deviceRenameBrief(language: Language, origin: string, deviceName: string, id: string) {
  const endpoint = `${origin}/agent/v1/device-name/confirm`;
  const body = JSON.stringify({ update_id: id });
  if (language === "ja") return `HTTPS アドレスが ${origin} の既存の Custom Connector を見つけて、表示名を「Muse 本機ファイル - ${deviceName}」に更新し、コネクタの指示内のデバイス名も「${deviceName}」に更新してください。既存のエンドポイント、ツール、認証情報はそのまま使ってください。コネクタを特定できない、または更新できない場合は、止めて私に知らせてください。
変更が成功したら、このコネクタの既存の専用認証情報を使って、Content-Type: application/json、ボディ ${body} で POST ${endpoint} を送信してください。確認が失敗した場合は、HTTP ステータスとエラーを報告してください。`;
  if (language === "en") return `Find my existing Custom Connector for ${origin}. Rename it to “Muse Local Files - ${deviceName}” and use “${deviceName}” as the device name in its instructions. Keep its existing endpoint, tools, and credentials. If you cannot identify or update that connector, stop and tell me.
After the change succeeds, use this connector's existing dedicated credential to send POST ${endpoint} with Content-Type: application/json and body ${body}. If the confirmation fails, report the HTTP status and error.`;
  return `请找到 HTTPS 地址为 ${origin} 的现有 Custom Connector，把显示名称更新为「Muse 本机文件 - ${deviceName}」，并把连接器指令中的设备名称更新为「${deviceName}」。沿用原有地址、工具和专用凭证。如果无法确定连接器或无法修改，请停下来告诉我。
改名成功后，请使用该连接器已有的专用凭证发送 POST ${endpoint}，Content-Type 为 application/json，请求体为 ${body}。回执失败时，请告诉我实际 HTTP 状态码和错误。`;
}

export function connectorBrief(
  language: Language,
  origin: string,
  trialInstruction: string,
  deviceName: string,
  capabilities: ConnectorCapabilities | boolean = true,
  tokenNote = "",
) {
  const caps: ConnectorCapabilities = typeof capabilities === "boolean"
    ? { search: true, read: true, write: true, exec: capabilities }
    : capabilities;
  const trimmedNote = tokenNote.trim();

  if (language === "ja") {
    const noteLine = trimmedNote ? `\nこのトークンの用途メモ（ローカル参考）: ${trimmedNote}` : "";
    const introduction = deviceName
      ? `デバイス「${deviceName}」用に、名前が「Muse 本機ファイル - ${deviceName}」の Custom Connector を設定してください。HTTPS ベース URL は ${origin}、API プレフィックスは /agent/v1 です。${noteLine}
コネクタを作成または名前変更する前に、デバイス名を私に確認してください。この URL を使うコネクタが既にある場合は、その表示名を更新してください。要求された名前が別の URL で使われている場合は、進める前に別の名前を選ばせてください。
このコネクタはデバイス「${deviceName}」専用です。私がデバイスを指定していない、または名前が曖昧な場合は、どのデバイスを使うか聞いてください。このデバイスを名指しした場合は、このコネクタだけを使ってください。利用できない場合は、その旨を報告し、別のデバイスへ切り替えないでください。以下のセットアップテストにはこのコネクタを使ってください。`
      : `名前が「Muse 本機ファイル」の Custom Connector を設定してください。HTTPS ベース URL は ${origin}、API プレフィックスは /agent/v1 です。${noteLine}`;
    const lines: string[] = [
      "- GET /agent/v1/roots は roots.search、roots.read、roots.write（および exec の可否）を返し、このトークンに許可された別名を列挙します。",
      "- POST /agent/v1/client/identity は {\"name\":\"現在のあなたの名前\"} を受け付けます。初回接続の検証時に 1 回呼び出し、現在の Muse 名を MuseLink へ同期してください。今後、会話内で私から名前を変更された場合は、MuseLink 側の表示名も同期してよいか先に私へ確認し、同意を得てからこのエンドポイントで更新してください（無断で変更しないでください）。",
    ];
    if (caps.read || caps.search) {
      lines.push("- GET /agent/v1/locations/desktop はローカルデスクトップの root、path、absolute_path を返します。デスクトップが許可範囲内にある場合、その場所の特定に使ってください。");
    }
    if (caps.search) {
      lines.push("- POST /agent/v1/search は {\"name\":\"ファイル名の一部\",\"limit\":30} を受け付けます。任意フィールド: root、extensions、modified_since_ms、modified_before_ms、cursor。ドライブまたはルート別名が分かる場合は、その root を先に渡してください。結果には hits、complete、scanning、backend、scopes、任意の next_cursor と retry_after_ms が含まれます。各ヒットには root、path、kind、size、modified_ms があります。scanning が true の間は、現在の結果とまだインデックス中のスコープを示し、retry_after_ms 待ってから再試行してください。インデックスが未完了、または complete が false の場合は、カバー範囲が不完全だと伝えてください。ページングする場合は next_cursor を cursor として渡し、他のクエリパラメータは同じに保ってください。");
      lines.push("- search が error search_index_cleared とともに HTTP 409 を返した場合は、MuseLink の「設定 → データ」を開いて「インデックスを再作成」を選択するようユーザーに伝えてください。再検索する前にユーザーを待ってください。");
    }
    if (caps.read) {
      lines.push("- GET /agent/v1/list?root=<alias>&path=<相対フォルダー> はフォルダーを一覧します。ルートを一覧する場合は path を空にしてください。");
      if (caps.write) {
        lines.push("- ファイル全体の JSON 読み取りと書き込みは edit_version を返します。既存ファイルを編集する際は書き込み JSON の if_version に指定し、HTTP 412 の場合は再読込して統合してください。");
      }
      lines.push("- GET /agent/v1/read?root=<alias>&path=<相対ファイル> は、最大 10 MiB のファイルについて encoding（\"text\" または \"base64\"）と content を返します。画像やバイナリファイルでは、&raw=1 を付けて生バイトを直接受け取る方法を優先してください（Base64 の膨張がなく、メタデータは Content-Type、ETag、X-File-* ヘッダーに入ります）。4 MiB を超えるファイル、または HTTP 413 の後は、&offset=<バイト>&limit=<バイト> でチャンク読み取りしてください（推奨: &raw=1&limit=4194304、JSON チャンクなら &limit=2097152、JSON 1 チャンク最大 4 MiB）。後続チャンクには &if_match=<etag> を渡して同時編集に備え、チャンクが転送途中で切れた場合は、そのチャンクだけを再試行してください。");
    }
    if (caps.write) {
      lines.push("- POST /agent/v1/write は {\"root\":\"alias\",\"path\":\"相対ファイル\",\"content\":\"ファイル内容\",\"encoding\":\"text\"} を受け付けます。encoding は base64 も使えます。ファイルの書き込みは私が明示的に頼んだ場合だけ行ってください。");
      lines.push("- POST /agent/v1/mkdir は {\"root\":\"alias\",\"path\":\"相対フォルダー\"} を受け付けます。フォルダーの作成は私が明示的に頼んだ場合だけ行ってください。");
    }
    if (caps.exec) {
      lines.push("- POST /agent/v1/exec は、許可済みプロジェクトのサブフォルダー内でコマンドを実行します（ドライブのルート直下は不可）。{\"root\":\"alias\",\"cwd\":\"プロジェクトフォルダーの相対パス\",\"mode\":\"direct\",\"program\":\"git\",\"args\":[\"status\"],\"reason\":\"意図の要約\"} の形式を優先してください。シェルのパイプラインやスクリプトには、program/args の代わりに mode を \"powershell\" または \"cmd\" にして \"command\" を渡してください。コマンドは既定で Windows の書き込み制限付きサンドボックス内で実行されます。高速で自動許可されるコマンドは HTTP 200 を直接返します。長時間かかるジョブや承認が必要なジョブは、job_id、status（\"running\" または \"awaiting_approval\"）、retry_after_ms とともに HTTP 202 を返します。status が \"awaiting_approval\" または \"running\" の間は、止まってチャットでの私の返信を待たないでください。承認ダイアログは Windows 上に自動で表示されます（120 秒でタイムアウト）。status が終端状態（\"completed\"、\"failed\"、\"timed_out\"、\"cancelled\"、\"denied\"、\"expired\"）になるまで、GET /agent/v1/exec/<job_id>?wait_ms=20000 をすぐにポーリングし続けてください。私が承認または拒否するか、ジョブが終われば、エンドポイントは即座に返ります。status が \"expired\" または \"denied\" になった場合は、自動で再試行せず、その旨を明確に報告してください。ポーリングの上限は \"awaiting_approval\" で連続 8 回、\"running\" で連続 18 回までとし、それでも終わらない場合は job_id と現在の status を報告し、POST /agent/v1/exec/<job_id>/cancel で中止するか尋ねてください。");
    }
    return `${introduction}
専用の agent-token はセキュリティカードで収集してください。各リクエストには Authorization: Bearer <token> を送ってください。トークンは別々に保管し、${origin}/agent/v1/ へのリクエストにだけ使ってください。会話には結果だけを表示してください。

API は JSON を返します。POST リクエストでは Content-Type: application/json を送り、GET のクエリパラメータは URL エンコードしてください。root には許可済みの別名を、path にはその中の相対パスを使ってください。
${lines.join("\n")}

セットアップが完了したら、まず POST /agent/v1/client/identity で現在のあなたの名前を同期し、続けてコネクタを一度検証してください。${trialInstruction} リクエストが失敗した場合は、エンドポイント、HTTP ステータス、実際のエラーを報告してください。`;
  }

  if (language === "en") {
    const noteLine = trimmedNote ? `\nToken local note (for reference): ${trimmedNote}` : "";
    const introduction = deviceName
      ? `Set up a Custom Connector for the device “${deviceName}”, named “Muse Local Files - ${deviceName}”. Its HTTPS base URL is ${origin} and its API prefix is /agent/v1.${noteLine}
Confirm the device name with me before creating or renaming the connector. If a connector already uses this URL, update its display name. If the requested name exists for a different URL, ask me to choose a distinct name before proceeding.
This connector serves only “${deviceName}”. Ask me which device to use if I haven't specified one or the name is ambiguous. If I name this device, use only this connector. If it is unavailable, report that and don't switch to a different device. Use this connector for the setup test below.`
      : `Set up a Custom Connector named “Muse Local Files”. Its HTTPS base URL is ${origin} and its API prefix is /agent/v1.${noteLine}`;
    const lines: string[] = [
      "- GET /agent/v1/roots returns roots.search, roots.read, roots.write (and exec availability), listing the aliases authorized for this token.",
      "- POST /agent/v1/client/identity accepts {\"name\":\"your current name\"}. Call it once during initial setup verification to register your current Muse name in MuseLink. If I later ask you to change your name in chat, ask me first whether to sync the new name to MuseLink, and call this endpoint only after I confirm (never rename silently).",
    ];
    if (caps.read || caps.search) {
      lines.push("- GET /agent/v1/locations/desktop returns root, path, and the absolute_path of the local Desktop. Use this to locate the Desktop if it is within the authorized scope.");
    }
    if (caps.search) {
      lines.push("- POST /agent/v1/search accepts {\"name\":\"part of the file name\",\"limit\":30}. Optional fields: root, extensions, modified_since_ms, modified_before_ms, and cursor. If you know the drive or root alias, pass it as root first. Results include hits, complete, scanning, backend, scopes, and optional next_cursor and retry_after_ms. Each hit has root, path, kind, size, and modified_ms. When scanning is true, show the current results and scopes still being indexed, wait for retry_after_ms, and try again. If indexing is unfinished or complete is false, say that coverage is incomplete. To paginate, pass next_cursor as cursor and keep the other query parameters the same.");
      lines.push("- If search returns HTTP 409 with search_index_cleared, ask the user to open Settings → Data in MuseLink and select Rebuild index. Wait for the user before searching again.");
    }
    if (caps.read) {
      lines.push("- GET /agent/v1/list?root=<alias>&path=<relative-folder> lists a folder. Use an empty path to list the root.");
      if (caps.write) {
        lines.push("- Whole-file JSON reads and writes return edit_version. Pass it as if_version when editing an existing file; reread and merge on HTTP 412.");
      }
      lines.push("- GET /agent/v1/read?root=<alias>&path=<relative-file> returns encoding (\"text\" or \"base64\") and content for files up to 10 MiB. For images or binary files, prefer adding &raw=1 to receive raw bytes directly (no Base64 overhead; metadata in Content-Type, ETag, and X-File-* headers). For files larger than 4 MiB—or after HTTP 413—read in chunks using &offset=<bytes>&limit=<bytes> (recommended: &raw=1&limit=4194304, or JSON chunking with &limit=2097152, max 4 MiB per JSON chunk). Pass &if_match=<etag> on subsequent chunks to guard against concurrent edits, and if a chunk drops mid-transfer, retry only that chunk.");
    }
    if (caps.write) {
      lines.push("- POST /agent/v1/write accepts {\"root\":\"alias\",\"path\":\"relative file\",\"content\":\"file content\",\"encoding\":\"text\"}. Encoding may also be base64. Write files only at my explicit request.");
      lines.push("- POST /agent/v1/mkdir accepts {\"root\":\"alias\",\"path\":\"relative folder\"}. Create folders only at my explicit request.");
    }
    if (caps.exec) {
      lines.push("- POST /agent/v1/exec runs a command inside an authorized project subfolder (never a bare drive root). Prefer {\"root\":\"alias\",\"cwd\":\"relative project folder\",\"mode\":\"direct\",\"program\":\"git\",\"args\":[\"status\"],\"reason\":\"brief intent\"}. For shell pipelines or scripts, set mode to \"powershell\" or \"cmd\" and pass \"command\" instead of program/args. Commands run inside a Windows write-restricted sandbox by default. Fast auto-allowed commands return HTTP 200 directly; long-running or approval-required jobs return HTTP 202 with job_id, status (\"running\" or \"awaiting_approval\"), and retry_after_ms. When status is \"awaiting_approval\" or \"running\", do NOT stop and wait for me to reply in chat—the approval dialog pops up automatically on Windows (120s timeout). Immediately keep polling GET /agent/v1/exec/<job_id>?wait_ms=20000 until status reaches a terminal state (\"completed\", \"failed\", \"timed_out\", \"cancelled\", \"denied\", or \"expired\"). The endpoint returns immediately once I approve/deny or the job finishes. If status becomes \"expired\" or \"denied\", report it clearly instead of retrying automatically. Cap polling at 8 consecutive calls for \"awaiting_approval\" and 18 consecutive calls for \"running\"; if still unfinished, report the job_id and current status and ask whether to cancel via POST /agent/v1/exec/<job_id>/cancel.");
    }
    return `${introduction}
Use a security card to collect the dedicated agent-token. Send Authorization: Bearer <token> on each request. Store it separately and use it only for requests to ${origin}/agent/v1/. Show only the results in the conversation.

The API returns JSON. Send Content-Type: application/json for POST requests and URL-encode GET query parameters. Use the authorized alias as root and the relative path within it as path.
${lines.join("\n")}

Once setup is complete, first call POST /agent/v1/client/identity to sync your current name, then verify the connector once. ${trialInstruction} If a request fails, report the endpoint, HTTP status, and actual error.`;
  }

  const noteLine = trimmedNote ? `\n此令牌 Muse 备注（仅供参考）：${trimmedNote}` : "";
  const introduction = deviceName
    ? `请为设备「${deviceName}」配置名为「Muse 本机文件 - ${deviceName}」的 Custom Connector。HTTPS 地址为 ${origin}，接口前缀为 /agent/v1。${noteLine}
创建或改名前请向我确认设备名称。若此地址已有连接器，请更新它的显示名称。若同名连接器指向其他地址，请先让我选择一个不同的名称。
此连接器只对应设备「${deviceName}」。若我没有指定设备，或名称有歧义，请先问我要用哪台。点名这台设备时，只使用此连接器。若设备不可用，请报告情况，不要自动换到其他设备。下方的接入试用请使用此连接器。`
    : `请配置一个名为「Muse 本机文件」的 Custom Connector。HTTPS 地址为 ${origin}，接口前缀为 /agent/v1。${noteLine}`;
  const lines: string[] = [
    "- GET /agent/v1/roots 返回 roots.search、roots.read、roots.write（以及 exec 是否可用），各自列出此令牌实际获授权的目录别名。",
    "- POST /agent/v1/client/identity 接收 {\"name\":\"你的当前名称\"}。首次接入验证时请先调用一次此接口，把你当前的 Muse 名字同步给 MuseLink 便于识别；之后若我在对话中为你改了名字，请先询问我是否同步更新到 MuseLink，得到我明确同意后再调用此接口同步（未经同意切勿擅自改名）。",
  ];
  if (caps.read || caps.search) {
    lines.push("- GET /agent/v1/locations/desktop 返回 root、path 和本机桌面的 absolute_path。需要定位桌面时使用，桌面须在授权范围内。");
  }
  if (caps.search) {
    lines.push("- POST /agent/v1/search 接收 {\"name\":\"文件名的一部分\",\"limit\":30}。可选 root、extensions、modified_since_ms、modified_before_ms 和 cursor。知道磁盘或根目录别名时优先传对应的 root。返回 hits、complete、scanning、backend、scopes 及可选 next_cursor、retry_after_ms。命中含 root、path、kind、size、modified_ms。若 scanning 为 true，按 retry_after_ms 等待后再查，先告知当前有哪些结果及未完成的范围。扫描未结束或 complete 为 false 时，标明覆盖还不完整。分页时把 next_cursor 作为下一次的 cursor，其余查询参数保持一致。");
    lines.push("- 若搜索返回 HTTP 409 且 error 为 search_index_cleared，告诉用户在桌面连接器的「设置 → 数据」中点「重新建立索引」。等待用户操作后再搜索。");
  }
  if (caps.read) {
    lines.push("- GET /agent/v1/list?root=<目录别名>&path=<相对目录> 列出目录。列根目录时 path 填空字符串。");
    if (caps.write) {
      lines.push("- 整文件 JSON 读取与写入均返回 edit_version。编辑已有文件时请在写入 JSON 传入 if_version；收到 HTTP 412 时先重读再合并。");
    }
    lines.push("- GET /agent/v1/read?root=<目录别名>&path=<相对文件> 返回 encoding（text 或 base64）和 content，整文件 JSON 读取上限为 10 MiB。读取图片或二进制文件时优先加 &raw=1 直接获取原始字节流（无 Base64 膨胀，元信息在 Content-Type、ETag 与 X-File-* 响应头中）。文件超过 4 MiB 或收到 HTTP 413 时，使用 &offset=<字节偏移>&limit=<分片字节数> 分片读取（优先 &raw=1&limit=4194304；若需 JSON 则用 &limit=2097152，JSON 单片上限 4 MiB）。后续分片携带 &if_match=<etag> 防止读取中途文件变更；若单个分片传输中断，只需重试该分片。");
  }
  if (caps.write) {
    lines.push("- POST /agent/v1/write 接收 {\"root\":\"目录别名\",\"path\":\"相对文件\",\"content\":\"文件内容\",\"encoding\":\"text\"}，encoding 也可以为 base64。写入仅按我的明确请求执行。");
    lines.push("- POST /agent/v1/mkdir 接收 {\"root\":\"目录别名\",\"path\":\"相对目录\"}，仅按我的明确请求建目录。");
  }
  if (caps.exec) {
    lines.push("- POST /agent/v1/exec 在已授权的具体项目子目录内执行命令（不可直接传盘符根目录）。优先使用直调模式：{\"root\":\"目录别名\",\"cwd\":\"项目相对路径\",\"mode\":\"direct\",\"program\":\"git\",\"args\":[\"status\"],\"reason\":\"简要意图\"}；需要管道或脚本时把 mode 设为 \"powershell\" 或 \"cmd\" 并传 \"command\"。命令默认运行在 Windows 写受限沙箱中。快速且免审批的命令会直接返回 HTTP 200 与完整输出；耗时或需人工审批的任务返回 HTTP 202（含 job_id、status 为 \"running\" 或 \"awaiting_approval\"、retry_after_ms）。若状态为 \"awaiting_approval\" 或 \"running\"，不要中断当前工作流或停下来等我在聊天里回复——电脑端会自动置顶弹出审批窗（120 秒有效），请直接持续轮询 GET /agent/v1/exec/<job_id>?wait_ms=20000 直到进入终态（\"completed\"、\"failed\"、\"timed_out\"、\"cancelled\"、\"denied\"、\"expired\"）；我一旦在电脑上点允许/拒绝或任务结束，该接口会立刻返回，无需我回聊天报备。若状态变为 \"expired\"（审批超时）或 \"denied\"（已拒绝），请直接告知我，不要自动重试。轮询请设上限：\"awaiting_approval\" 最多连续 8 次，\"running\" 最多连续 18 次；达到上限仍未结束时，汇报 job_id 与当前状态，并询问是否通过 POST /agent/v1/exec/<job_id>/cancel 中止。");
  }
  return `${introduction}
请用安全卡片收集此连接专用的 agent-token，每次请求发送 Authorization: Bearer <令牌>。使用独立的凭证项，只在请求 ${origin}/agent/v1/ 下的接口时使用。对话中只显示调用结果。

接口返回 JSON。POST 请求发送 Content-Type: application/json。GET 查询参数需做 URL 编码。各路径使用授权别名 root 与该别名内的相对路径 path。
${lines.join("\n")}

接入后请先调用 POST /agent/v1/client/identity 同步你当前的名称，再验证一次。${trialInstruction} 若调用失败，请报告实际接口、HTTP 状态码和错误。`;
}
