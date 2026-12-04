<p align="center">
  <img src="assets/muselink-logo.png" alt="MuseLink アプリアイコン" width="128">
</p>

<h1 align="center">MuseLink — Muse 向けリモート・マルチデバイスコネクタ</h1>

<p align="center">
  ネットワークを越えて Muse を複数の Windows・Linux・macOS コンピューターへ安全にリモート接続：デバイス名で正確に指定し、複数 Muse の同時接続に対応しながら Muse ごとの専用トークンで操作権限と対象フォルダーツリーを個別に制御し、許可済みファイルの検索・読み書きや Windows 書き込み制限付きサンドボックス＋ローカル承認でのコマンド実行が行えます。
</p>

<p align="center">
  <a href="README.md">简体中文</a> · <a href="README.en.md">English</a> · <a href="README.ja.md">日本語</a> · <a href="README.ko.md">한국어</a> ·
  <a href="https://github.com/Aenvo/MuseLink/releases/latest">最新版をダウンロード</a> ·
  <a href="#クイックスタート">クイックスタート</a> · <a href="#ソースからビルド">ソースからビルド</a> ·
  <a href="CHANGELOG.ja.md">変更履歴</a>
</p>

<p align="center">
  <img alt="Windows x64" src="https://img.shields.io/badge/Windows-x64-0078D4">
  <img alt="Linux x64" src="https://img.shields.io/badge/Linux-x64-FCC624?logo=linux&amp;logoColor=black">
  <img alt="macOS Universal" src="https://img.shields.io/badge/macOS-Universal-181717?logo=apple&amp;logoColor=white">
  <img alt="Tauri 2" src="https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri&amp;logoColor=white">
  <a href="./LICENSE"><img alt="MIT License" src="https://img.shields.io/badge/License-MIT-green"></a>
</p>

![MuseLink の概要ページ。接続状態、公開エンドポイント、ファイルアクティビティを表示](assets/readme/ja/overview.png)

## 主な特長

- **どこからでもリモート接続**：固定グローバル IP や複雑なポート開放は不要。Tailscale Funnel（既定・公開）、Tailscale Serve（Tailnet 内限定・非公開）、独自ドメインの Cloudflare 名前付きトンネルの 3 方式で暗号化 HTTPS エンドポイントを構築し、Muse から安全にリモート接続できます。
- **マルチデバイスを名前で指定**：自宅のデスクトップ、仕事用ノート PC、Mac、Linux ホストをまとめて接続可能。デバイスごとに独立した名前とコネクタを持ち、デバイス名で正確に指定でき、別デバイスへ誤って切り替わりません（名前変更の確認同期にも対応）。
- **複数 Muse の個別トークンとツリー型権限絞り込み**：1 台の PC で複数の Muse ごとに独立した専用トークン（SHA-256 ハッシュのみ保存）を発行し、操作スイッチと許可済みフォルダー／サブフォルダーツリーを個別に制限。個別の有効化・ローテーション・取り消し、Muse 名自動同期、AI が変更できない Muse メモでの承認・監査確認に対応します。
- **細かな権限管理と高速ファイル転送**：指定フォルダーまたはローカル固定ドライブ単位で許可範囲を設定。認証情報やシステムパスの既定保護、OS ハンドル検証、高速インデックス検索、大容量ファイルのチャンク読み取り・生バイナリ直接転送に対応します。
- **サンドボックス実行とローカル承認（Windows）**：既定ではオフ。有効にするとワークスペース固有 SID の書き込み制限付きサンドボックス内でリモートからプロジェクトコマンドを実行でき、重要な操作は自動で前面表示される承認ダイアログとリアルタイムのロングポーリングで安全に制御できます。

## 画面プレビュー

右下の設定ガイドに沿って、ファイルアクセス権限の設定、公開接続の準備、Muse への接続、初回テストを順に進められます。後から「ファイル権限」でフォルダーやドライブの許可範囲やローカルコマンド実行のオン／オフを調整したり、「接続」で複数 Muse ごとの専用トークンや操作・ツリー型フォルダー範囲を管理したり、「設定 → データ」でローカルファイルインデックス・ログ・トークンを管理できます。

<table>
  <tr>
    <td width="33%" align="center">
      <a href="assets/readme/ja/setup-guide.png"><img src="assets/readme/ja/setup-guide.png" alt="接続タブと右下の初回設定ガイド。Muse に接続する手順とコピーボタンを表示"></a><br>
      <sub>初回設定 · Muse に接続</sub>
    </td>
    <td width="33%" align="center">
      <a href="assets/readme/ja/file-access.png"><img src="assets/readme/ja/file-access.png" alt="ファイル権限タブ。許可済みフォルダーと書き込み制限付きコマンドサンドボックスのスイッチを表示"></a><br>
      <sub>ファイル権限 · 許可範囲とコマンドサンドボックス</sub>
    </td>
    <td width="33%" align="center">
      <a href="assets/readme/ja/settings.png"><img src="assets/readme/ja/settings.png" alt="設定タブ。一般の起動・システムトレイ設定とデータ管理セクションを表示"></a><br>
      <sub>設定 · 一般とデータ管理</sub>
    </td>
  </tr>
  <tr>
    <td width="33%" align="center">
      <a href="assets/readme/ja/multi-tokens.png"><img src="assets/readme/ja/multi-tokens.png" alt="接続タブの複数 Muse 専用トークン一覧。Muse 名自動同期、メモ、初回接続待ち状態を表示"></a><br>
      <sub>複数 Muse 管理 · 個別トークンと名前同期</sub>
    </td>
    <td width="33%" align="center">
      <a href="assets/readme/ja/token-editor.png"><img src="assets/readme/ja/token-editor.png" alt="Muse トークン編集ダイアログ。操作スイッチ、無効時ツールチップ、ツリー型フォルダー選択を表示"></a><br>
      <sub>権限の絞り込み · 操作スイッチとフォルダーツリー</sub>
    </td>
    <td width="33%" align="center">
      <a href="assets/readme/ja/approval-dialog.png"><img src="assets/readme/ja/approval-dialog.png" alt="コマンド承認ダイアログ。呼び出し元 Muse 確認カード、クリック可能な対象フォルダー、コマンドコピーボタンを表示"></a><br>
      <sub>コマンド承認 · 呼び出し元 Muse の確認</sub>
    </td>
  </tr>
</table>

スクリーンショットは MuseLink の画面イメージです。フォルダー、URL、アクセス統計にはデモデータを使用しています。

## 主な機能

| 機能 | できること |
| --- | --- |
| リモート安全接続 | 固定グローバル IP やポート転送は不要。既定の Tailscale Funnel に加え、Tailscale Serve（Tailnet 内限定・インターネット非公開）と独自ドメインの Cloudflare 名前付きトンネルに対応し、用途に応じて安全に接続できます。 |
| マルチデバイス連携 | 複数台の Windows・Linux・macOS コンピューターを同時に接続。デバイスごとに独立した名前・コネクタ・専用トークンを持ち、Muse からデバイス名で正確に指定でき、名前変更の確認同期にも対応します。 |
| ファイルアクセス権限 | 指定したフォルダーとそのサブフォルダー、またはローカルの固定ドライブを許可範囲として選択できます。認証情報や重要なシステムパスは既定で保護されます。 |
| リモートファイルツール | 高速なファイル名検索、フォルダー一覧、ファイル読み取り、書き込み・フォルダー作成を Muse から利用でき、大容量ファイルのチャンク読み取りや `raw=1` 生バイナリ直接転送にも対応します。 |
| 制御されたコマンド実行 | 既定ではオフです。有効にすると、許可済みのプロジェクトサブフォルダー内で開発ツールや制御された PowerShell / cmd を、ワークスペース固有 SID の Windows 書き込み制限付きサンドボックスと 3 段階ローカル承認ダイアログのもとでリモート実行できます。 |
| デスクトップ支援（Windows x64） | ローカルで 1 つのウィンドウを選んで承認すると、指定した Muse がコントロールを閲覧し、セマンティッククリックや値の設定、チェックボックス操作を行えます。スクリーンショット閲覧、座標クリック、キーボード入力も許可できます。 |
| 専用トークン | 「接続」で複数の Muse ごとに独立した専用トークンを作成し（SHA-256 ハッシュのみ保存、平文は 1 回限り表示）、操作やフォルダー範囲を個別に絞り込み可能。個別の有効化・ローテーション・取り消し、Muse 名の自動同期、呼び出し元記録と自動伏せ字に対応します。 |
| デスクトップ管理 | 時間範囲・結果・表示内容・キーワードでログを絞り込み、「設定 → データ」で使用量確認・ログ消去・エクスポート（`JSONL` / `CSV`）やローカルインデックスを管理できます。アプリ内アップデート確認、いつでも閉じられる新バージョン通知、GitHub 同期の変更履歴／リリースノートダイアログ、サインイン時のサイレント自動起動、閉じるときにシステムトレイへ最小化、終了時の管理下子プロセス自動クリーンアップ、简体中文 / English / 日本語 / 한국어 の 4 言語 UI に対応しています。 |

## ダウンロードとインストール

[GitHub Releases](https://github.com/Aenvo/MuseLink/releases/latest) から Windows x64、Linux x64、または macOS Universal（Apple Silicon・Intel 両対応）ビルドを選択してください（Windows 版には WebView2 が必要です）。

| 配布形式 | ダウンロードと起動 |
| --- | --- |
| Windows ポータブル版 | `MuseLink-<version>-windows-x64-portable.zip` をダウンロードし、アーカイブ全体を展開して `muse-connector.exe` を起動します（新バージョン通知とダウンロードページへの直接リンクに対応）。 |
| Windows インストーラー版 | `MuseLink-<version>-windows-x64-setup.exe` をダウンロードしてインストールします（「アプリ情報 → 更新を確認」から Minisign 署名検証付きのアプリ内更新・自動再起動に対応）。 |
| Linux AppImage | `MuseLink-<version>-x86_64.AppImage` をダウンロードし、実行権限を付与してそのまま起動します（Minisign 署名検証付きのアプリ内更新・自動再起動に加え、AppImageUpdate 用の更新情報と `.zsync` にも対応）。 |
| Linux deb | `MuseLink-<version>-linux-x64.deb` をダウンロードし、パッケージマネージャーでインストールします（新バージョン通知・リリースノート表示・ダウンロードリンクに対応）。 |
| macOS インストーラー（Universal） | `MuseLink-<version>-macos-universal.dmg` を開き、`MuseLink.app` を `Applications` へドラッグしてインストールします（Apple Silicon・Intel 両対応、新バージョン通知とダウンロードリンクに対応）。 |
| macOS ポータブル版（Universal） | `MuseLink-<version>-macos-universal.app.zip` を展開してそのまま `MuseLink.app` を利用できます。 |

同じリリースに含まれる `SHA256SUMS.txt` でダウンロードしたファイルを検証できます。MuseLink の実行ファイルとインストーラーはコード署名されていないため、Windows で不明な発行元の警告が表示される場合があります。

> **macOS 初回起動時の重要なご注意：** macOS ビルドは Apple Developer ID による署名・公証（Notarization）を行っていないため、ブラウザーからダウンロードした初回起動時に Gatekeeper にブロックされます。次の手順で許可してください：
> 1. 一度 `MuseLink.app` を開こうとした後、**システム設定 → プライバシーとセキュリティ** の「セキュリティ」欄を開き、**このまま開く** をクリックします。
> 2. macOS Sequoia（15 以降）で「壊れているため開けません」と表示される場合は、ターミナルで一度だけダウンロード隔離属性を解除してください：
>    ```bash
>    xattr -dr com.apple.quarantine /Applications/MuseLink.app
>    ```
> （ローカルで直接ビルドしたい場合は、下の [ソースからビルド → Linux](#linux) / [macOS](#macos) を参照してください。）

## クイックスタート

既定の接続方法を使うには、[Tailscale](https://tailscale.com/download) をインストールしてサインインしてください。

1. 「概要」または「接続」で「設定ガイドを開始」をクリックします。
2. 許可するフォルダーまたはドライブを選択します。ドライブモードでは利用可能なローカル固定ドライブが既定ですべて選択されます。メニューを開いて絞り込めます。
3. Muse 専用トークンを生成し、選択した接続方式を準備します（Funnel は公開アクセスを許可、Serve は Muse から同一 Tailnet に到達可能か確認、Cloudflare は「接続」でドメインと名前付きトンネルを設定）。その後、接続を開始してエンドポイントを検証します。
4. このコンピューターのデバイス名を保存し、接続手順を Muse に送ります。Muse がその名前でコネクタを作成または更新したことを確認したら、Muse から表示されるセキュリティカードに専用トークンを貼り付けます。
5. 許可範囲内の機密でないファイルを選び、Muse が返す内容を確認します。

複数台のコンピューターを接続する場合は、それぞれ別のデバイス名、個別のコネクタ、個別の専用トークンを使用します。Muse には「ノートパソコンで `hello.txt` を探して」のようにデバイス名を指定して依頼してください。接続済みデバイスの名前を変更したいときは、「接続」で新しい名前を保存してから更新手順をコピーして Muse に貼り付けます。Muse から確認が届くと更新待ち状態が自動で解除されます。Muse 側で新しい名前を確認した後に「接続」から手動で確認することもできます。

最初にファイル権限を保存すると、バックグラウンドでファイルインデックスが作成されます（Windows は同梱の Everything を優先し、macOS はシステム標準の Spotlight 検索を優先して未インデックス領域では内蔵ディレクトリインデックスへ自動フォールバックします）。個別の Muse トークンの作成・ローテーション・有効化／無効化・取り消し・権限絞り込みは「接続」で、ローカルデータ・インデックスの使用量確認／再作成・ログの消去／エクスポート・全トークンの一括取り消しは「設定 → データ」で管理できます。表示言語（初回起動時はシステム言語を自動検出し、中国語・日本語・韓国語以外は英語を既定表示）、サインイン時の自動起動、閉じるときにシステムトレイへ最小化する設定は「設定 → 一般」から変更できます。初期の File Bridge（`/api/*`）互換が必要な場合は、「設定 → 互換性」から旧 `/api` インターフェースの切り替えと旧トークンの管理を行えます（MuseLink v0.1.0 以降は不要）。

### デスクトップ支援（Windows x64）

「接続」で対象のトークンに「デスクトップ支援をリクエスト」を許可し、最新の接続手順をコピーしてください。Muse からリクエストが届いたら、ウィンドウを選び、閲覧のみか操作も許可するかをローカルで選択します。有効期間は 10 分で、メインウィンドウやトレイから終了できます。1 台で承認待ちまたは実行中のセッションを同時に 1 件まで受け付けます。監査ログにはトークン、アプリ、操作と結果を記録し、コントロールの内容や入力値は保存しません。

承認ダイアログの「Muse にウィンドウのスクリーンショット閲覧を許可する」は既定でオフです。有効にすると、そのセッション中に選択したウィンドウの PNG を Muse が必要に応じて取得できます。コントロールツリーだけでは対象や操作結果を確認できないときに利用できます。ウィンドウに表示される機密情報も画像に含まれることがあります。セッションが終了すると画像は取得できません。監査ログには要求と結果だけが記録されます。

座標クリックやキーボード入力を許可するには、承認時に操作モードを選び、スクリーンショットと前面ウィンドウへの入力を有効にしてください。選んだウィンドウを前面に置いてください。スクリーンショットの参照は 45 秒間有効で、入力 1 回に使えます。クリックの座標は元の PNG を基準にし、ウィンドウの内容領域に限られます。短いテキスト、Enter、Tab、Esc、Backspace、方向キーに対応します。移動、サイズ変更、フォーカスの変更後は画像を取得し直します。入力には Windows のウィンドウメッセージを使います。ハードウェアの生入力を必要とするアプリは反応しない場合があります。

Windows のテスト用ウィンドウで実際の Muse を使い、コントロール操作、画像の読み取り、座標クリック、テキスト入力、Backspace を個別に確認しました。Electron のテスト用ウィンドウでも画像に基づく入力をローカルで確認しました。コントロールツリーやウィンドウメッセージへの対応はアプリによって異なります。前面表示やフォーカスのエラーが出た場合は、対象ウィンドウを戻して画像を取得し直してください。

## 権限と接続の境界

- **デスクトップ支援（Windows x64）**。初期状態ではオフです。ファイルおよびコマンドの権限から独立しています。[agent-desktop 1.4.0](https://github.com/vercel-labs/agent-desktop/releases/tag/v1.4.0) の Windows x64 ネイティブ版を別途インストールしてください。MuseLink は npm の既定のグローバルインストール先と自身の実行ファイルと同じディレクトリから `agent-desktop-win32-x64.exe` を探し、SHA-256 を検証します。
  - Windows のロックやセキュアデスクトップへの切り替えを検知すると、デスクトップ支援を終了します。再開にはローカルで改めて承認が必要です。

- **ファイルと機密パスの保護**：Muse の操作は保存されたアクセス権限の範囲と現在の OS アカウントの権限に制限されます。フォルダー選択時はファイルシステム上の識別情報で重複判定するため、大文字小文字を区別するボリュームでは同名異ケースのフォルダーを個別に許可できます。認証情報フォルダー、トークンを含む設定ファイル、ブラウザーの認証情報ストア（`~/.muse-bridge`、`~/.ssh`、`~/.aws`、`~/.gnupg`、`~/.docker`、`~/.kube`、`~/.azure`、gcloud、`~/.npmrc`、`~/.pypirc`、macOS の `~/Library/Keychains`、Chrome / Edge / Firefox の認証情報コンテナーなど）は既定で除外され、システムフォルダー、スタートアップ／自動起動フォルダー、シェルプロファイル、`.gitconfig`、アプリ自身のディレクトリ（macOS の `.app` バンドルを含む）は既定で書き込み保護されます。読み取りとアトミック書き込みは、開いた OS ハンドル越しに実パスと属性を検証して実行されます。
- **ワークスペースごとの書き込み制限付きサンドボックス**：ローカルコマンド実行は Windows 専用かつ既定でオフになっており、「ファイル権限」から有効化して読み書き可能な範囲を少なくとも 1 つ許可した場合のみ Muse への接続手順に案内されます（有効化後は接続手順を送り直してください）。コマンドは Windows の書き込み制限付きサンドボックス（`CreateRestrictedToken(WRITE_RESTRICTED)` と `JobObject` によるメモリ・プロセス数のハード制限。実行タイムアウトは Job Object の時間制限ではなくランタイム側のポーリングで強制）内で実行され、ワークスペースの正規パスから SHA-256 で派生した固有 SID により、書き込み先を対象のプロジェクトサブフォルダーとジョブ専用の一時フォルダーに制限します（ドライブルート直下での実行は拒否され、兄弟・親フォルダー間でも互いに書き込めません）。ただし、制限付きトークンには `Everyone`（S-1-1-0）と `RESTRICTED`（S-1-5-12）の SID も含まれるため、これらの SID に書き込み権限が与えられている場所（Everyone に書き込みを許可した共有フォルダーやカスタム ACL のフォルダーなど）にも書き込めます。また、サンドボックスが制限するのは書き込みのみで、読み取りは隔離されず実行ユーザーの権限で行われます。内部環境変数や認証情報系の環境変数は除去され、サンドボックス初期化に失敗した場合は非サンドボックスへフォールバックせず失敗で停止します。
- **3 段階のリスク分類と自動前面表示の承認ダイアログ**：
  - **自動許可**：プロジェクト内の一般的な読み取り専用コマンドや標準ビルド／テストコマンド（`git status`/`diff`/`log`、`cargo test`/`check`、`pnpm build`、`pytest` など）は中断なく実行され、短時間で完了した場合は HTTP 200 を直接返します。読み取り専用の直接実行コマンドはワークスペースの書き込み ACL を変更しません。
  - **プロジェクト単位のセッション承認**：プロジェクト内で初めて `powershell` / `cmd` を使う場合、依存関係の追加・変更、または `git push` を実行する場合は、ウィンドウを自動で前面に表示して承認ダイアログを開きます（120 秒でタイムアウトし既定で拒否）。`GET /agent/v1/exec/<job_id>?wait_ms=20000` のロングポーリングにより、チャットで手動返信しなくても承認・拒否や完了が即座に Muse へ伝わります。「今回のみ許可」または「このセッションでプロジェクトを許可」（4 時間有効・フォルダー単位で分離、「ファイル権限 → セッション許可を取り消す」でいつでも解除可能）を選択できます。
  - **常に単回承認**：機密パス、親ディレクトリ参照（`..`）、強制プッシュ、再帰／強制削除、システム管理ツール、難読化スクリプト、ダウンロード＆即時実行（download cradle）、または `unsandboxed` 指定のリクエストは、セッション許可を使えず常に 1 回ごとの承認が必要です。
- **緊急停止・伏せ字・クリーン終了**：コマンド実行のオフや接続の一時停止を行うと、すべての実行中コマンドと承認待ちジョブを即座に中止して子プロセスツリーを終了します。個別の Muse 専用トークンを無効化・ローテーション・取り消した場合は、そのトークンのジョブとセッション許可のみ停止し、他の接続済み Muse には影響しません。ファイル権限を縮小して保存した際も、権限を失ったプロジェクトの実行中コマンド（子プロセスを含む）を停止し、関連する承認とセッションを取り消します（書き込み済みファイルは保持され、他プロジェクトは継続します）。監査ログ・実行時ログは `mfa_` 専用トークンを自動で伏せ、呼び出し元トークン名を記録し、「ログ」画面で「ファイル操作」「コマンド実行」ごとに絞り込みおよび `JSONL` / `CSV` エクスポートができます。アプリ終了時には Windows の JobObject 経由で管理下の `Everything.exe`、`cloudflared`、コマンド子プロセスを自動で終了します。
- **権限変更と旧 `/api` の互換性**：最初にアクセス権限を保存すると、選択した範囲に対して検索・読み取り・書き込みが有効になります。指定フォルダーへ切り替えると元の許可範囲に含まれる操作だけが引き継がれ、フォルダーからドライブへ切り替える際は選択ドライブでの全操作有効化を確認します。初期の File Bridge 向け旧 `/api` インターフェースは既定でオフになっており（`/api/*` はすべて 404 を返し、旧トークンも自動生成せず、公開面は `/agent/v1` のみになります。旧 File Bridge のみを利用中の環境はアップグレード時に自動でオンを維持）、必要に応じて「設定 → 互換性」から切り替えられます。旧 API は指定フォルダーまたは既存の旧設定の範囲に限定され（現在の Muse のドライブ権限には影響しません）、旧 File Bridge の読み取り専用設定を維持し、旧 `/api/write` では文字列 `content` の明示指定を必須としています（空ファイルは `"content": ""`）。
- **複数 Muse トークン・接続診断とトンネル**：1 台のコンピューターで複数の Muse 向けに独立した専用トークンを作成できます（ディスクには SHA-256 ハッシュのみ保存し、平文は作成時・個別ローテーション時に 1 回限り表示してプライバシー保護クリップボードへコピー可能。従来の `agent-token` はアップグレード時に自動移行します）。トークンごとに操作権限とフォルダー範囲の絞り込み、個別の有効化・ローテーション・取り消し、および `POST /agent/v1/client/identity` による Muse 名の自動同期（AI が変更できないローカルメモと併用して承認ダイアログや監査ログに表示）に対応します。Linux と macOS では認証情報ディレクトリを `0700`、トークンファイルを `0600` の所有者限定権限で保護します。ローカルおよび接続先の認証確認には `GET /agent/v1/health` のみを許可する短命なメモリ限定プローブ資格情報を使用するため許可フォルダー数に影響されず、一時的な障害では最長 2 分間隔のバックオフで自動復旧を継続します（ポートや転送設定の競合時は自動再試行を停止し、解消後に「今すぐ再試行」から復帰できます）。Cloudflare の名前付きトンネルはローカルの `/ready` でエッジ接続を確認し、「接続」画面にプロセス状態・エッジ接続・ローカル検証時刻・分類済みエラー診断（生ログは記録しません）を表示します。Muse アプリを動かす端末（Mac・スマートフォン・タブレットなど）と接続先コンピューターが同じ Tailscale アカウントでサインインしておりインターネットへ公開したくない場合は、「接続」で **Tailscale Serve（Tailnet 内のみ）** を選択できます（操作側端末への MuseLink 導入は不要です）。Tailscale Funnel はポート `443`（既定）・`8443`・`10000` に、Tailscale Serve は任意の HTTPS ポート（`1–65535`）に対応し、ポート `443` を使用する他のサービスと共存できます（選択したポートに同一ローカルポート向けの `tailscale serve` 設定がある場合、Funnel モードは自動で公開 Funnel へ昇格させず切り替えを案内し、Serve モードも公開中の Funnel を誤って引き継ぎません。既存の手動 Serve / Funnel 設定は借用扱いとなり、一時停止や終了時はローカル API のみ停止して手動設定や外部で変更された転送設定を保持します）。Cloudflare の名前付きトンネルにはアカウント内の利用可能なドメインが必要です。プロバイダーやポートの変更で接続 URL が変わった場合は Muse 側の URL も更新してください。
- **ファイルサイズ上限・大容量読み取り・条件付き書き込み**：`/agent/v1/read` の一括 JSON 読み取り上限は **10 MiB** で、読み取りおよび `/agent/v1/write` の応答に内容ハッシュ `edit_version` を返します。既存ファイルの更新時に `if_version` を渡すと同一 MuseLink インスタンス内の競合書き込みを HTTP 412 で検出し、再読込して統合できます（外部のローカルエディターはコミットロックを共有しません）。さらに `offset` / `limit` によるチャンク読み取り（総ファイルサイズに**固定上限なし**、JSON チャンクは既定 2 MiB・最大 4 MiB、`if_match` / `ETag` で途中変更を検出）と、`raw=1` による生バイナリ直接転送（Base64 膨張なし、1 リクエスト最大 32 MiB、4 MiB 超はトンネルの安定性のため 4 MiB チャンクを推奨）に対応しています。単一ファイルの書き込み上限は **10 MiB**、旧 `/api/read` は v0.3 互換のため **2 MiB** を維持しています。

## ソースからビルド

### Windows

Windows、WebView2、Node.js 22.12 以降、pnpm、Rust MSVC ツールチェーン、Visual Studio C++ Build Tools が必要です。リポジトリのルートから次を実行して開発環境を起動します。

```powershell
pnpm -C muse-connector install --frozen-lockfile
pnpm -C muse-connector tauri dev
```

開発モードでは本番とは分離されたローカル設定とシミュレーション接続を使用します。フロントエンドのビルド、テスト実行、NSIS インストーラー作成は次のとおりです。

```powershell
pnpm -C muse-connector build
cargo test --manifest-path muse-connector/src-tauri/Cargo.toml --locked
pnpm -C muse-connector tauri build --bundles nsis
```

インストーラーは `muse-connector/src-tauri/target/release/bundle/nsis/` に出力されます。`TAURI_SIGNING_PRIVATE_KEY` を設定せずに未署名のローカルインストーラーをビルドする場合は、`--config '{\"bundle\":{\"createUpdaterArtifacts\":false}}'` を付けて実行してください。バイナリのみ必要な場合は `pnpm -C muse-connector tauri build --no-bundle` を実行すると `muse-connector/src-tauri/target/release/muse-connector.exe` が生成されます。

### Linux

Rust ツールチェーン、Node.js 22.12 以降、pnpm、およびシステムパッケージ `build-essential`、`pkg-config`、`libwebkit2gtk-4.1-dev`、`libgtk-3-dev`、`libayatana-appindicator3-dev`、`librsvg2-dev`、`libsoup-3.0-dev`、`libxdo-dev`、`libssl-dev` が必要です。Debian / Ubuntu では次を実行します。

```bash
sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev libgtk-3-dev \
  libayatana-appindicator3-dev librsvg2-dev libsoup-3.0-dev libxdo-dev libssl-dev
```

リポジトリのルートから実行します。

```bash
pnpm -C muse-connector install --frozen-lockfile
pnpm -C muse-connector build
cargo test --manifest-path muse-connector/src-tauri/Cargo.toml --locked
pnpm -C muse-connector tauri build --no-bundle
```

リリースバイナリは `muse-connector/src-tauri/target/release/muse-connector` に出力されます。ローカル UI 開発には同じく `pnpm -C muse-connector tauri dev` を使用できます（Windows と同じ分離構成）。

**設定：** Linux 版 Tailscale をインストールした後、一度 `sudo tailscale set --operator=$USER` を実行してください。実行しないとアプリから Funnel を構成できません（serve 設定が拒否されます）。

**制限：** サンドボックス付きコマンド実行（`exec`）は現在 Windows 専用です。Linux では無効のままフェイルクローズで動作します。

### macOS

Rust ツールチェーン、Node.js 22.12 以降、pnpm、および Xcode Command Line Tools（`xcode-select --install`）が必要です。リポジトリのルートから実行します。

```bash
pnpm -C muse-connector install --frozen-lockfile
pnpm -C muse-connector build
cargo test --manifest-path muse-connector/src-tauri/Cargo.toml --locked
pnpm -C muse-connector tauri build --bundles app --config '{"bundle":{"createUpdaterArtifacts":false}}'
```

アプリバンドルは `muse-connector/src-tauri/target/release/bundle/macos/` に出力されます。バイナリのみ必要な場合は `pnpm -C muse-connector tauri build --no-bundle` を実行すると `muse-connector/src-tauri/target/release/muse-connector` が生成されます。ローカル UI 開発には同じく `pnpm -C muse-connector tauri dev` を使用できます。

**設定：** 公式サイトまたは Mac App Store から Tailscale アプリをインストールしてサインインしてください。アプリバンドル内の CLI（`/Applications/Tailscale.app/Contents/MacOS/Tailscale`）と Homebrew でインストールした `tailscale` / `cloudflared`（`/opt/homebrew/bin`）を自動検出します。「ローカルドライブを管理（選択した範囲で全操作を許可）」でデスクトップ・書類・ダウンロードなどの保護フォルダーへアクセスする際は、システム確認ダイアログで許可するか、「システム設定 → プライバシーとセキュリティ」で `MuseLink` に該当権限または「フルディスクアクセス」を付与してください。

**制限：** サンドボックス付きコマンド実行（`exec`）は現在 Windows 専用です。macOS では無効のままフェイルクローズで動作します。また、配布済みの macOS ビルドは現在アドホック署名かつ未公証のため、ブラウザーからダウンロードした初回起動時に Gatekeeper にブロックされます（上の「ダウンロードとインストール」の手順で許可するか、このセクションの手順でローカルビルドをご利用ください）。

## コミュニティ

本プロジェクトは [LINUX DO](https://linux.do/) コミュニティと連携・紹介されています。公開可能な不具合報告、互換性フィードバック、機能提案は GitHub Issues から歓迎しています。

## ライセンスと謝辞

本プロジェクトは [MIT License](./LICENSE) のもとでオープンソース公開されています。旧ファイル API は [muse-file-bridge](https://github.com/TTNAN/muse-file-bridge) v0.3 プロトコルに基づいています。サードパーティ製コンポーネントとライセンス表示については [THIRD_PARTY_NOTICES.md](./THIRD_PARTY_NOTICES.md) をご覧ください。
