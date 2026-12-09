# Phoenix 解析メモ

Discord Phoenixネイティブクライアントの解析記録。自分用のメモなので雑ですが、同じことやる人の助けになれば。

対象ビルド(2026-11-28時点):

- release channel: `release/phoenix_desktop`
- version: 0.1.0-dev.20261123093910.gb71ec80
- client_build_number: 678271 / native_build_number: 2208
- Discord.exe 518,388,664 bytes、x64、Rust(+GPUI)、Electronではない

## データの流れ

- ゲートウェイのREADYに `apex_experiments` が乗ってくる
- クライアントは `store\<ユーザーID>\cache.sqlite` の `meta` テーブル `experiments` キーに
  `user`(旧式bucket実験) / `apex`(数値ID→variant) / `apex_guild` を保存する
- `device_prefs.json` に `libdiscord.apex_installation`(インストール単位の割当)もある
- 実験の参照は文字列の名前を murmur3_32 でハッシュして割当mapを引く方式
  (メタデータは `surface/apex/experiments/metadata` から来る)
- 実験オーバーライドの仕組みがクライアント内に存在(`set_experiment_override` コマンド、
  `libdiscord.experiment_overrides` prefsキー、「Experiments Overrides Active」バッジ)。未検証

## アクセスゲートの構造

ゲート本体は `ops-surfaces/src/client_access.rs` と `discord-desktop/src/app/access_gate.rs`。

- ルールは静的テーブル(2エントリ、各40バイト):
  `{ "2026-11-phoenix-app-access", 許可バリアント[1] }` と `{ "2026-11-phoenix-rollout", 許可バリアント[1] }`
- チェック関数(このビルドでは rva 0xB4C9949):
  1. ready判定(`cmp dword [rcx+0x8E88], 2` など) → 未readyはunknown
  2. murmur3(実験名) でクライアントの割当を引き、`flags & 8` が立ってたらスキップ
  3. 割当のvariantがルールのリスト([1])に入ってるか。どちらかの実験でも1なら許可
  - 戻り値は3値: 1=許可 / 0=不許可 / 2=unknown
- allowed wrapper(rva 0xB4C98AF): ready && check==1
- 状態をまとめて書き込む関数(rva 0xB4C9E4F): 許可→state=2、
  そうでなければ最近(7日以内)の別アカウント履歴があればstate=1、それ以外0
- discord-desktop側のルータが `desktop_access_gate_blocked` をpublishすると
  `access_gate.rs` のゲート画面(「This app isn't available for your account」)になる

## Amecordのパッチ

2関数の先頭を書き換えるだけ:

```
variant-check  (rva 0xB4C9949): 41 57 41 56 56 57 53 ... → B8 01 00 00 00 C3 (mov eax,1; ret)
allowed-wrapper(rva 0xB4C98AF): 56 48 83 EC 20 ...       → B0 01 C3             (mov al,1; ret)
```

関数の探し方(オフセットに依存しない方法):

1. `2026-11-phoenix-app-access` / `2026-11-phoenix-rollout` の全出現位置からVA候補を作る
2. 8アラインでu64を舐めて、ルールテーブルの構造に一致する場所を探す
   (name→nameA、len=26、次の+0x28がnameB/len=23、list が u64=1 へのポインタ、など)
3. .text内の rip相対lea(disp32) でルールテーブルを参照してる場所を探す
4. .pdata(RUNTIME_FUNCTION)からそのサイトを含む関数の境界を出す
5. 関数先頭がプロローグ(41 57 41 56 56 57 53)と一致するか確認
6. その関数への E8 相対callを全セクションから探し、
   プロローグ(56 48 83 EC 20 48 89 CE)で始まり、ready判定を呼んでる側が allowed wrapper

書き換え元のバイトは `amecord.unpatch` に保存して、unpatchで戻せるようにしてます。

## そのほか見つけたこと

- `app/modules/` はプラグイン機構ではなく外部プロセス(discord_clips.exe)の置き場所
- updaterはProject Phoenix(vibeyard.tools)専用で、staffサインインしないと何もチェックしない
- 設定の「開発者」セクション、devtools quick actions(強制クラッシュボタン等)は内部ビルド用
- env変数が大量にある: `LIBDISCORD_ENV`, `LIBDISCORD_API_BASE`, `DISCORD_DESKTOP_LOG`,
  `DISCORD_DESKTOP_DEVTOOLS_OPEN` など。`LIBDISCORD_ENV=local` でローカルスタック向けになる
- ローカライズはexe埋め込み(NUL区切りのUTF-8ブロック)。 Updatesページ系は日本語訳がなく英語が出る

## カスタムテーマ(2026-11-28追記)

Phoenixには最初からカスタムテーマ機能が入っている。ただしNitroゲート:

- 外観設定に `custom_theme_editor.rs`(色ピッカー付きエディタ)がある
- 非Nitroだと「Only with Nitro.」のアップセルバナー(`appearance_custom_themes_upsell`)が出るだけ
- 保存先は `desktop.appearance.saved_custom_theme`(device_prefs.json)
- `share_custom_theme` コマンドもある

**解除はパッチ不要。** 開発者パネルに「Premium Type Override」が実装済み:

```
premium-type-override  "Overrides the client's local premium type."
none        → Non-Nitro
tier_0      → Nitro Basic
tier_1      → Nitro Classic
tier_2      → Nitro Standard
```

開発者 → Premium Type Override を Nitro Standard にすると外観にエディタが出る。
ローカル判定だけなのでテーマは普通に使える(サーバー側の特典は別話)。

ほかに関連キー: `desktop.appearance.custom_theme` / `gradient_preset` / `mode_themes` /
`local_theme` / `follow_system` / `same_as_device`。CLIに `--theme` フラグもある
("appearance: theme pinned by --theme" というログ文字列)。

クライアント内にはCSSエンジンも存在する(CSSプロパティテーブル、`var(--font-display)`、
`.mh-ai-loader{display:flex;...}` など)。生CSSを当てるのは mana のフックが必要で別案件。

## やりたいこと / 既知の問題

- テーマJSONのフォーマット確定(エディタで一度保存して device_prefs を読む)→
  themes/ から `amecord theme` で適用できるようにする
- 設定画面にAmecordのページを足したい。GPUIのフックが必要で、sunbirdがやってるのは
  まさにそれ。丸ごと作るにはもう少し解析がいる
- FontChanger(インストール済みフォントから指定)
- オフラインのメンバーが薄い表示にならない(従来のDiscordだとグレーになる)件

## 起動クラッシュ事件(2026-12-02)

build-expiry のエントリパッチ(`C7 01 00 00 00 00 48 89 C8`)を当てたexeで、
起動0.3秒で C0000096(特権命令)クラッシュ。原因:

- その9バイトは**関数エントリではなく関数途中のガード**(pdataも確認してなかった)
- 9バイト目は元コードだと `ja rel8` のオペコードで、rel8のオペランド(+9)が残る。
  パッチ後の流れは `mov rax,rcx` の次にそのオペランドを**命令として実行**する。
  実際は `68`(push imm32)としてデコードされ、その先 `6E`(OUTS)で特権例外
- 教訓: **関数内パッチは命令境界を必ずダンプで確認する**。pdataで関数境界を出して、
  置換後の末尾から元のストリームに合流できる形にしないと死ぬ
- 対応: expiryパッチはパッチセットから削除。router の je→jmp だけでゲート画面は
  防げる(gate+dev+router で起動・サインインまで確認済み)。unpatch経路では
  旧バージョンが当てた分を戻せるように expiry_revert は残してある

## device_prefs.json の値の型(2026-12-02追記)

- `libdiscord.premium_type_override` は **素のJSON文字列** `"tier_2"` で書く。
  `"\"tier_2\""`(ネスト引用)だとクライアントがロード時に型不一致で捨てて、
  次の自分による再書き込みでキーごと消える
- `libdiscord.developer_options` は `true`(bool)。
- クライアントは device_prefs.json を随時自分で再書きする。書いたキーが
  再書き込み後も残ってるかで「クライアントに受け入れられたか」が分かる
- ファイルはクライアントが掴んでることがあるので、amecord側はrenameリトライ付き

## build expiry(2026-12-07)

14日で「This build has expired. Please update to the latest version.」のゲートが出る。

- 仕組み: `libdiscord::build_expiry` が commit_time + 14日 を期限として計算
  (ログの `expired_at_ms` = commit_time + 1209600秒、ピッタリ14日)
- 期限切れ時は gateway に接続しない("not connecting" + 上記メッセージ)
- commit_time は **ASCII 10桁**でビルドメタデータblobに埋め込み
  (40桁のcommit shaの直後: "...b05399c174fd7a4d" + "1795426750" + "040b990aa..."。
  BUILD_TAG "release/phoenix_desktop" + version の少し手前)
- 対策: その10バイトを現在時刻に書き換えるだけ(同長データパッチ、コード無触)。
  `amecord expiry` で単発実行、`patch` でも自動リフレッシュ、
  hook DLL はアタッチのたびにロードイメージ上で書き換えるので inject でも効く
  (書く値は "9999999999" = 西暦2286、実質無期限)
- ステータス関数エントリの10バイトパッチ(旧9バイト版の正しい形):
  `C7 01 00 00 00 00 48 89 C8 C3` = mov dword [rcx],0(0=valid); mov rax,rcx; ret。
  先頭の `ja rel8`(opcode@+8 + operand@+9)を丸ごと消費するので命令境界が生きる。
  旧版はoperandを残して実行が突っ込み特権命令で起動死した
- 実証: commit_time を本当の期限切れ値に戻しても READY まで繋がる=機能は完全死
- unpatch は sidecar の orig(operand込み10バイト)で戻る。sidecar無しでは operand
  が復元できない。旧9バイト形式だけはoperand触ってないのでsidecar不要で戻せる
- 期限の内訳: remaining > 7日 → status 0(valid)、≤7日 → status 1(warn, 残日数)、
  期限切れ → status 2(+deadline)。ステータスは out struct の f0

## hook DLL(2026-12-02時点)

- `amecord inject` で起動中のプロセスに LoadLibraryW リモートスレッドで注入。
  未起動なら CREATE_SUSPENDED で起動→注入→resume
- dllはアタッチ時に自分のexeを読んで locate し、ロード済みイメージへ直接パッチ
  (VirtualProtect + FlushInstructionCache)。suspended起動ならクライアントの
  コードが走る前に完了する=ファイル書き換えなしでゲート回避まで行ける
- VEH + UnhandledExceptionFilter で例外を amecord_hook.log に記録
  (AV/不正命令/特権命令/スタックオーバーフローのみ、32件で抑止)
- 検証: cmd.exe への注入と非phoenixホストでのスキップ、off_to_rva と
  detect の rva のクロスチェックテスト。phoenixプロセス内でのメモリパッチは
  ファイルパッチ済みと同じバイトになるので実質確認はこれから

## ウィジェットについて

右下に出すフライアウトは素のWin32で書いてある(user32/gdi32/dwmapi/shell32 のFFIのみ)。
ポイント:

- DwmSetWindowAttribute(DWMWA_WINDOW_CORNER_PREFERENCE=33, DWMWCP_ROUND) で角丸
- WS_EX_NOACTIVATE + SetForegroundWindow を呼ばない = フォーカスを絶対に奪わない。
  フルスクリーンのゲーム中に出ても前が遮られるだけで、入力は取られない
- ホバー反色は TrackMouseEvent(TME_LEAVE)。閉じる条件はクリック/15秒タイマ
- 項目: 設定フォルダを開く(%LOCALAPPDATA%\DiscordPhoenix)、テーマフォルダを開く(themes/)
